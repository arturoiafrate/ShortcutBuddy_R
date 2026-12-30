use super::*;
use std::path::PathBuf;

const BACKUP_RETENTION: usize = 5;

fn sqlite_error(message: impl Into<String>) -> rusqlite::Error {
    rusqlite::Error::SqliteFailure(
        rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_ERROR),
        Some(message.into()),
    )
}

fn backup_before_migration(
    connection: &Connection,
    database_path: &Path,
    schema_version: i64,
) -> rusqlite::Result<PathBuf> {
    let directory = database_path.with_extension("backups");
    std::fs::create_dir_all(&directory)
        .map_err(|error| sqlite_error(format!("could not create backup directory: {error}")))?;
    let timestamp = unix_time_seconds()?;
    let mut backup = directory.join(format!("history-v{schema_version}-{timestamp}.sqlite"));
    let mut suffix = 1;
    while backup.exists() {
        backup = directory.join(format!(
            "history-v{schema_version}-{timestamp}-{suffix}.sqlite"
        ));
        suffix += 1;
    }
    let destination = backup.to_string_lossy().into_owned();
    connection
        .execute("VACUUM INTO ?1", [destination.as_str()])
        .map_err(|error| {
            sqlite_error(format!(
                "could not back up database before migration: {error}"
            ))
        })?;
    let mut backups: Vec<PathBuf> = std::fs::read_dir(&directory)
        .map_err(|error| sqlite_error(format!("could not list backups: {error}")))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "sqlite")
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("history-v"))
        })
        .collect();
    backups.sort();
    let excess = backups.len().saturating_sub(BACKUP_RETENTION);
    for old in backups.into_iter().take(excess) {
        let _ = std::fs::remove_file(old);
    }
    Ok(backup)
}

impl History {
    pub(crate) fn open(path: impl AsRef<Path>, cipher: Cipher) -> rusqlite::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let new_database = !path.exists();
        let connection = Connection::open(&path)?;
        connection.busy_timeout(Duration::from_millis(2_000))?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        let now = unix_time_seconds()?;
        let schema_version: i64 =
            connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if schema_version > SCHEMA_VERSION {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let migration_backup = if schema_version > 0 && schema_version < SCHEMA_VERSION {
            Some(backup_before_migration(&connection, &path, schema_version)?)
        } else {
            None
        };
        connection.execute_batch(
            "BEGIN IMMEDIATE;
             CREATE TABLE IF NOT EXISTS clipboard_history (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 text TEXT NOT NULL UNIQUE,
                 byte_len INTEGER NOT NULL CHECK (byte_len > 0)
             );
              CREATE TABLE IF NOT EXISTS preferences (
                  key TEXT PRIMARY KEY,
                  value TEXT NOT NULL
              );
              CREATE TABLE IF NOT EXISTS applications (
                  id INTEGER PRIMARY KEY,
                  app_name TEXT NOT NULL UNIQUE,
                  display_name TEXT NOT NULL,
                  description TEXT,
                  user_defined INTEGER NOT NULL DEFAULT 0,
                  usage_count INTEGER NOT NULL DEFAULT 0,
                  legacy_id INTEGER
              );
              CREATE TABLE IF NOT EXISTS shortcuts (
                  id INTEGER PRIMARY KEY,
                  app_id INTEGER NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
                  keys_storage TEXT NOT NULL,
                  description TEXT NOT NULL,
                  category TEXT,
                  user_defined INTEGER NOT NULL DEFAULT 0,
                  default_keys TEXT NOT NULL,
                  usage_count INTEGER NOT NULL DEFAULT 0,
                  starred INTEGER NOT NULL DEFAULT 0,
                  legacy_id INTEGER,
                  UNIQUE (app_id, legacy_id)
              );
                 DROP TABLE IF EXISTS legacy_imports;
                 CREATE UNIQUE INDEX IF NOT EXISTS idx_applications_name_nocase
                     ON applications(app_name COLLATE NOCASE);
                 CREATE INDEX IF NOT EXISTS idx_shortcuts_app_id ON shortcuts(app_id);
                ",
        )?;
        if schema_version < TIMESTAMP_SCHEMA_VERSION {
            connection.execute(
                "ALTER TABLE clipboard_history
                 ADD COLUMN captured_at INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
            connection.execute(
                "UPDATE clipboard_history SET captured_at = ?1 WHERE captured_at = 0",
                [now],
            )?;
        }
        if schema_version < PINNED_SCHEMA_VERSION {
            connection.execute(
                "ALTER TABLE clipboard_history
                 ADD COLUMN is_pinned INTEGER NOT NULL DEFAULT 0",
                [],
            )?;
        }
        if schema_version < SNIPPET_SCHEMA_VERSION {
            connection.execute_batch(
                "CREATE TABLE snippets (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    title TEXT NOT NULL,
                    content TEXT NOT NULL,
                    updated_at INTEGER NOT NULL
                 );
                 CREATE TABLE snippet_tags (
                    snippet_id INTEGER NOT NULL REFERENCES snippets(id) ON DELETE CASCADE,
                    tag TEXT NOT NULL,
                    normalized_tag TEXT NOT NULL,
                    PRIMARY KEY (snippet_id, normalized_tag)
                 );
                 CREATE INDEX idx_snippets_updated_at
                    ON snippets(updated_at DESC, id DESC);",
            )?;
        }
        if schema_version < SNIPPET_CREATED_AT_SCHEMA_VERSION {
            connection.execute_batch(
                "ALTER TABLE snippets ADD COLUMN created_at INTEGER NOT NULL DEFAULT 0;
                 UPDATE snippets SET created_at = updated_at WHERE created_at = 0;",
            )?;
        }
        if schema_version < CONTENT_KIND_SCHEMA_VERSION {
            connection.execute_batch(
                "ALTER TABLE clipboard_history ADD COLUMN content_kind TEXT NOT NULL DEFAULT 'text';
                 ALTER TABLE snippets ADD COLUMN content_kind TEXT NOT NULL DEFAULT 'text';",
            )?;
            backfill_content_kinds(&connection)?;
        }
        if schema_version < ENCRYPTED_SCHEMA_VERSION {
            migrate_to_encrypted(&connection, &cipher)?;
            connection.execute(
                "INSERT INTO preferences (key, value) VALUES (?1, '1')
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                [SCRUB_PENDING_KEY],
            )?;
        }
        if schema_version < ICONS_SCHEMA_VERSION {
            connection.execute_batch(
                "CREATE TABLE application_icons (
                    app_id INTEGER PRIMARY KEY REFERENCES applications(id) ON DELETE CASCADE,
                    auto_png BLOB,
                    auto_source TEXT,
                    uploaded_png BLOB,
                    revision INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL
                 );",
            )?;
        }
        if schema_version < IMAGE_SCHEMA_VERSION {
            connection.execute_batch(
                "CREATE TABLE clipboard_history_v11 (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     payload_kind TEXT NOT NULL DEFAULT 'text',
                     payload_cipher BLOB NOT NULL,
                     byte_len INTEGER NOT NULL CHECK (byte_len > 0),
                     captured_at INTEGER NOT NULL DEFAULT 0,
                     is_pinned INTEGER NOT NULL DEFAULT 0,
                     content_kind TEXT NOT NULL DEFAULT 'text',
                     image_width INTEGER,
                     image_height INTEGER
                 );
                 INSERT INTO clipboard_history_v11
                     (id, payload_kind, payload_cipher, byte_len, captured_at, is_pinned, content_kind)
                     SELECT id, 'text', text_cipher, byte_len, captured_at, is_pinned, content_kind
                     FROM clipboard_history;
                 DROP TABLE clipboard_history;
                  ALTER TABLE clipboard_history_v11 RENAME TO clipboard_history;",
            )?;
        }
        if schema_version < SCRIPTS_SCHEMA_VERSION {
            connection.execute_batch(
                "CREATE TABLE buddybar_scripts (
                    id INTEGER PRIMARY KEY,
                    name TEXT NOT NULL COLLATE NOCASE UNIQUE,
                    description TEXT NOT NULL,
                    source_cipher BLOB NOT NULL
                );",
            )?;
            let source = cipher
                .seal(SAMPLE_SCRIPT, crypto::SCRIPT_SOURCE)
                .map_err(crypto_error)?;
            connection.execute(
                "INSERT INTO buddybar_scripts (name, description, source_cipher)
                 VALUES (?1, ?2, ?3)",
                params![
                    "sample",
                    "Esempio: argomenti, output e codice di uscita",
                    source
                ],
            )?;
        }
        if schema_version < EXPANSIONS_SCHEMA_VERSION {
            connection.execute_batch(
                "CREATE TABLE IF NOT EXISTS text_expansions (
                    id INTEGER PRIMARY KEY,
                    name TEXT NOT NULL COLLATE NOCASE UNIQUE,
                    content_cipher BLOB NOT NULL
                );",
            )?;
        }
        if schema_version < SCRIPT_LANGUAGES_SCHEMA_VERSION {
            connection.execute_batch(
                "ALTER TABLE buddybar_scripts ADD COLUMN language TEXT NOT NULL DEFAULT 'js'
                    CHECK (language IN ('js', 'ps'));
                 ALTER TABLE buddybar_scripts ADD COLUMN approved INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE buddybar_scripts ADD COLUMN api_approved INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE buddybar_scripts ADD COLUMN folders TEXT NOT NULL DEFAULT '[]';
                 UPDATE buddybar_scripts SET approved = 1;",
            )?;
        }
        if schema_version < SCRIPT_ALIAS_SCHEMA_VERSION {
            connection.execute_batch(
                "ALTER TABLE buddybar_scripts ADD COLUMN alias TEXT COLLATE NOCASE;
                 CREATE UNIQUE INDEX buddybar_scripts_alias ON buddybar_scripts(alias)
                     WHERE alias IS NOT NULL;",
            )?;
        }
        if schema_version < SCRIPT_STORAGE_SCHEMA_VERSION {
            connection.execute_batch(
                "CREATE TABLE IF NOT EXISTS script_storage (
                    script_id INTEGER NOT NULL REFERENCES buddybar_scripts(id) ON DELETE CASCADE,
                    key TEXT NOT NULL,
                    value_cipher BLOB NOT NULL,
                    byte_len INTEGER NOT NULL,
                    PRIMARY KEY (script_id, key)
                 );",
            )?;
        }
        connection.execute_batch(&format!(
            "PRAGMA user_version = {SCHEMA_VERSION};
             COMMIT;"
        ))?;
        if Self::scrub_pending(&connection)? {
            connection.execute_batch("PRAGMA secure_delete = ON; VACUUM;")?;
            connection.execute(
                "DELETE FROM preferences WHERE key = ?1",
                [SCRUB_PENDING_KEY],
            )?;
        }
        seed_default_catalog(&connection)?;
        Self::merge_duplicate_history(&connection, &cipher)?;
        connection.execute(
            "INSERT OR IGNORE INTO preferences (key, value) VALUES (?1, ?2)",
            params![
                preferences::ONBOARDING_KEY,
                if new_database { "pending" } else { "done" }
            ],
        )?;
        if schema_version < ENCRYPTED_SCHEMA_VERSION
            && let Some(backup) = migration_backup
            && backup.exists()
        {
            std::fs::remove_file(&backup).map_err(|error| {
                sqlite_error(format!(
                    "could not remove plaintext migration backup: {error}"
                ))
            })?;
        }
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        let _: String = connection.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        Ok(Self {
            connection,
            path,
            cipher,
            rules: ClipboardRules::default(),
        })
    }

    pub(crate) fn open_writer(path: impl AsRef<Path>, cipher: Cipher) -> rusqlite::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let connection = Connection::open(&path)?;
        connection.busy_timeout(Duration::from_millis(2_000))?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        let _: String = connection.query_row("PRAGMA journal_mode = WAL", [], |row| row.get(0))?;
        Ok(Self {
            connection,
            path,
            cipher,
            rules: ClipboardRules::default(),
        })
    }

    pub(crate) fn read_handle(&self) -> rusqlite::Result<Self> {
        let connection = Connection::open(&self.path)?;
        connection.busy_timeout(Duration::from_millis(2_000))?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        Ok(Self {
            connection,
            path: self.path.clone(),
            cipher: self.cipher.duplicate(),
            rules: ClipboardRules::default(),
        })
    }

    pub(super) fn scrub_pending(connection: &Connection) -> rusqlite::Result<bool> {
        connection
            .query_row(
                "SELECT value FROM preferences WHERE key = ?1",
                [SCRUB_PENDING_KEY],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map(|value| value.as_deref() == Some("1"))
    }
}

pub(super) fn backfill_content_kinds(connection: &Connection) -> rusqlite::Result<()> {
    for (table, column) in [("clipboard_history", "text"), ("snippets", "content")] {
        let rows = {
            let mut statement = connection.prepare(&format!("SELECT id, {column} FROM {table}"))?;
            statement
                .query_map([], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
                })?
                .collect::<Result<Vec<_>, _>>()?
        };
        for (id, text) in rows {
            let kind = detect_kind(&text);
            connection.execute(
                &format!("UPDATE {table} SET content_kind = ?1 WHERE id = ?2"),
                params![kind.storage_key(), id],
            )?;
        }
    }
    Ok(())
}

pub(super) fn migrate_to_encrypted(
    connection: &Connection,
    cipher: &Cipher,
) -> rusqlite::Result<()> {
    let clipboard_rows = {
        let mut statement = connection.prepare(
            "SELECT id, text, byte_len, captured_at, is_pinned, content_kind
             FROM clipboard_history ORDER BY id",
        )?;
        statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, String>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let snippet_rows = {
        let mut statement = connection.prepare(
            "SELECT id, title, content, created_at, updated_at, content_kind
             FROM snippets ORDER BY id",
        )?;
        statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, i64>(4)?,
                    row.get::<_, String>(5)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };
    let tag_rows = {
        let mut statement = connection.prepare(
            "SELECT snippet_id, tag, normalized_tag
             FROM snippet_tags ORDER BY snippet_id, normalized_tag",
        )?;
        statement
            .query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
    };

    connection.execute_batch(
        "DROP TABLE snippet_tags;
         DROP TABLE snippets;
         DROP TABLE clipboard_history;
         CREATE TABLE clipboard_history (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             text_cipher BLOB NOT NULL,
             byte_len INTEGER NOT NULL CHECK (byte_len > 0),
             captured_at INTEGER NOT NULL DEFAULT 0,
             is_pinned INTEGER NOT NULL DEFAULT 0,
             content_kind TEXT NOT NULL DEFAULT 'text'
         );
         CREATE TABLE snippets (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             title_cipher BLOB NOT NULL,
             content_cipher BLOB NOT NULL,
             created_at INTEGER NOT NULL,
             updated_at INTEGER NOT NULL,
             content_kind TEXT NOT NULL DEFAULT 'text'
         );
         CREATE TABLE snippet_tags (
             snippet_id INTEGER NOT NULL REFERENCES snippets(id) ON DELETE CASCADE,
             tag_index INTEGER NOT NULL,
             tag_cipher BLOB NOT NULL,
             normalized_cipher BLOB NOT NULL,
             PRIMARY KEY (snippet_id, tag_index)
         );
         CREATE INDEX idx_snippets_updated_at
             ON snippets(updated_at DESC, id DESC);",
    )?;
    for (id, text, byte_len, captured_at, is_pinned, content_kind) in clipboard_rows {
        let text_cipher = cipher
            .seal(&text, crypto::CLIPBOARD_TEXT)
            .map_err(crypto_error)?;
        connection.execute(
            "INSERT INTO clipboard_history
             (id, text_cipher, byte_len, captured_at, is_pinned, content_kind)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                text_cipher,
                byte_len,
                captured_at,
                is_pinned,
                content_kind
            ],
        )?;
    }
    for (id, title, content, created_at, updated_at, content_kind) in snippet_rows {
        let title_cipher = cipher
            .seal(&title, crypto::SNIPPET_TITLE)
            .map_err(crypto_error)?;
        let content_cipher = cipher
            .seal(&content, crypto::SNIPPET_CONTENT)
            .map_err(crypto_error)?;
        connection.execute(
            "INSERT INTO snippets
             (id, title_cipher, content_cipher, created_at, updated_at, content_kind)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                id,
                title_cipher,
                content_cipher,
                created_at,
                updated_at,
                content_kind
            ],
        )?;
    }
    let mut next_tag_index: HashMap<i64, i64> = HashMap::new();
    for (snippet_id, tag, normalized_tag) in tag_rows {
        let tag_index = next_tag_index.entry(snippet_id).or_insert(0);
        let tag_cipher = cipher
            .seal(&tag, crypto::SNIPPET_TAG)
            .map_err(crypto_error)?;
        let normalized_cipher = cipher
            .seal(&normalized_tag, crypto::SNIPPET_TAG_NORMALIZED)
            .map_err(crypto_error)?;
        connection.execute(
            "INSERT INTO snippet_tags
             (snippet_id, tag_index, tag_cipher, normalized_cipher)
             VALUES (?1, ?2, ?3, ?4)",
            params![snippet_id, *tag_index, tag_cipher, normalized_cipher],
        )?;
        *tag_index += 1;
    }
    Ok(())
}

pub(crate) fn unix_time_seconds() -> rusqlite::Result<i64> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?
        .as_secs();
    i64::try_from(seconds).map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
}

pub(super) fn unix_time_millis() -> rusqlite::Result<i64> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?
        .as_millis();
    i64::try_from(millis).map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
}
pub(super) fn seed_default_catalog(connection: &Connection) -> rusqlite::Result<()> {
    let application_count: i64 =
        connection.query_row("SELECT COUNT(*) FROM applications", [], |row| row.get(0))?;
    if application_count != 0 {
        return Ok(());
    }

    let defaults = default_catalog_database()?;
    let applications = read_seed_applications(&defaults)?;
    let shortcuts = read_seed_shortcuts(&defaults)?;
    let transaction = connection.unchecked_transaction()?;
    for app in &applications {
        transaction.execute(
            "INSERT INTO applications
                (app_name, display_name, description, user_defined, usage_count, legacy_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                app.name,
                app.description.as_deref().unwrap_or(&app.name),
                app.description,
                app.user_defined,
                app.usage_count,
                app.id
            ],
        )?;
    }
    let mut application_ids = HashMap::new();
    for app in &applications {
        let id: i64 = transaction.query_row(
            "SELECT id FROM applications WHERE app_name = ?1",
            [&app.name],
            |row| row.get(0),
        )?;
        application_ids.insert(app.id, id);
    }
    for shortcut in &shortcuts {
        let app_id = application_ids
            .get(&shortcut.app_id)
            .ok_or(rusqlite::Error::InvalidQuery)?;
        transaction.execute(
            "INSERT INTO shortcuts
                (app_id, keys_storage, description, category, user_defined,
                 default_keys, usage_count, starred, legacy_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                app_id,
                shortcut.keys_storage,
                shortcut.description,
                shortcut.category,
                shortcut.user_defined,
                shortcut.default_keys,
                shortcut.usage_count,
                shortcut.starred,
                shortcut.id
            ],
        )?;
    }
    transaction.commit()
}

pub(super) fn default_catalog_database() -> rusqlite::Result<Connection> {
    let connection = Connection::open_in_memory()?;
    connection.execute_batch(
        "CREATE TABLE applications (
             app_id INTEGER PRIMARY KEY AUTOINCREMENT,
             app_name TEXT NOT NULL UNIQUE,
             app_description TEXT,
             usage_count INTEGER DEFAULT 0,
             user_defined INTEGER DEFAULT 0
         );
         CREATE TABLE shortcuts (
             shortcut_id INTEGER PRIMARY KEY AUTOINCREMENT,
             app_id INTEGER NOT NULL REFERENCES applications(app_id) ON DELETE CASCADE,
             keys_storage TEXT NOT NULL,
             description TEXT NOT NULL,
             category TEXT,
             user_defined INTEGER DEFAULT 0,
             default_value TEXT,
             starred INTEGER DEFAULT 0,
             usage_count INTEGER DEFAULT 0
         );",
    )?;
    connection.execute_batch(include_str!(
        "../../resources/java-defaults/V1_1__Insert_Shortcuts.sql"
    ))?;
    connection.execute_batch(include_str!(
        "../../resources/java-defaults/V1_2__Add_Apps.sql"
    ))?;
    Ok(connection)
}

pub(super) struct SeedApplication {
    id: i64,
    name: String,
    description: Option<String>,
    user_defined: bool,
    usage_count: i64,
}

pub(super) struct SeedShortcut {
    id: i64,
    app_id: i64,
    keys_storage: String,
    description: String,
    category: Option<String>,
    user_defined: bool,
    default_keys: String,
    usage_count: i64,
    starred: bool,
}

pub(super) fn read_seed_applications(
    connection: &Connection,
) -> rusqlite::Result<Vec<SeedApplication>> {
    let mut statement = connection.prepare(
        "SELECT app_id, app_name, app_description, COALESCE(user_defined, 0),
                COALESCE(usage_count, 0)
         FROM applications ORDER BY app_id",
    )?;
    statement
        .query_map([], |row| {
            Ok(SeedApplication {
                id: row.get(0)?,
                name: row.get(1)?,
                description: row.get(2)?,
                user_defined: row.get::<_, i64>(3)? != 0,
                usage_count: row.get(4)?,
            })
        })?
        .collect()
}

pub(super) fn read_seed_shortcuts(connection: &Connection) -> rusqlite::Result<Vec<SeedShortcut>> {
    let mut statement = connection.prepare(
        "SELECT shortcut_id, app_id, keys_storage, description, category,
                COALESCE(user_defined, 0), default_value, COALESCE(usage_count, 0),
                COALESCE(starred, 0)
         FROM shortcuts ORDER BY shortcut_id",
    )?;
    statement
        .query_map([], |row| {
            let keys_storage: String = row.get(2)?;
            Ok(SeedShortcut {
                id: row.get(0)?,
                app_id: row.get(1)?,
                default_keys: row
                    .get::<_, Option<String>>(6)?
                    .unwrap_or(keys_storage.clone()),
                keys_storage,
                description: row.get(3)?,
                category: row.get(4)?,
                user_defined: row.get::<_, i64>(5)? != 0,
                usage_count: row.get(7)?,
                starred: row.get::<_, i64>(8)? != 0,
            })
        })?
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::HISTORY_RETENTION_SECONDS;
    use crate::storage::tests::*;

    #[test]
    fn schema_upgrade_preserves_existing_clipboard_history_and_preferences() {
        let db = TempDb::new();
        Connection::open(&db.0)
            .unwrap()
            .execute_batch(
                "CREATE TABLE clipboard_history (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     text TEXT NOT NULL UNIQUE,
                     byte_len INTEGER NOT NULL CHECK (byte_len > 0)
                 );
                 CREATE TABLE preferences (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO clipboard_history (text, byte_len) VALUES ('keep this', 9);
                 INSERT INTO preferences VALUES ('clipboard_capture_enabled', '1');
                  PRAGMA user_version = 3;",
            )
            .unwrap();

        let history = open(&db.0);
        assert_eq!(history.entries().unwrap()[0].text, "keep this");
        assert!(history.capture_enabled().unwrap());
        assert!(!history.onboarding_pending().unwrap());
        let backups: Vec<_> = std::fs::read_dir(db.0.with_extension("backups"))
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        assert!(backups.is_empty());
        assert_eq!(
            history
                .connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            SCHEMA_VERSION
        );
        let captured_at: i64 = history
            .connection
            .query_row(
                "SELECT captured_at FROM clipboard_history WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let now = unix_time_seconds().unwrap();
        assert!(captured_at <= now);
        assert!(now - captured_at < HISTORY_RETENTION_SECONDS);
        let pinned: i64 = history
            .connection
            .query_row(
                "SELECT is_pinned FROM clipboard_history WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(pinned, 0);
    }

    #[test]
    fn first_open_marks_onboarding_pending_until_finished() {
        let db = TempDb::new();
        let history = open(&db.0);
        assert!(history.onboarding_pending().unwrap());
        history.finish_onboarding().unwrap();
        assert!(!history.onboarding_pending().unwrap());
        drop(history);
        let reopened = open(&db.0);
        assert!(!reopened.onboarding_pending().unwrap());
    }

    #[test]
    fn migration_keeps_an_encrypted_backup_of_the_previous_schema() {
        let db = TempDb::new();
        let cipher = test_cipher();
        drop(History::open(&db.0, cipher.duplicate()).unwrap());
        Connection::open(&db.0)
            .unwrap()
            .execute_batch("DROP TABLE script_storage; PRAGMA user_version = 15;")
            .unwrap();

        let migrated = History::open(&db.0, cipher).unwrap();
        let backups: Vec<_> = std::fs::read_dir(db.0.with_extension("backups"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(backups.len(), 1);
        assert!(
            backups[0]
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("history-v15-")
        );
        let backup = Connection::open(&backups[0]).unwrap();
        let version: i64 = backup
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 15);
        let backed_up_tables: i64 = backup
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = 'script_storage'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(backed_up_tables, 0);
        let current: i64 = migrated
            .connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(current, SCHEMA_VERSION);
    }

    #[test]
    fn schema_v4_upgrade_adds_unpinned_flag_without_resetting_timestamps() {
        let db = TempDb::new();
        Connection::open(&db.0)
            .unwrap()
            .execute_batch(
                "CREATE TABLE clipboard_history (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     text TEXT NOT NULL UNIQUE,
                     byte_len INTEGER NOT NULL CHECK (byte_len > 0),
                     captured_at INTEGER NOT NULL DEFAULT 0
                 );
                 INSERT INTO clipboard_history (text, byte_len, captured_at)
                 VALUES ('keep timestamp', 14, 2000000000);
                 PRAGMA user_version = 4;",
            )
            .unwrap();

        let history = open(&db.0);
        let (captured_at, pinned): (i64, i64) = history
            .connection
            .query_row(
                "SELECT captured_at, is_pinned FROM clipboard_history WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(captured_at, 2_000_000_000);
        assert_eq!(pinned, 0);
        assert_eq!(
            history
                .connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            SCHEMA_VERSION
        );
    }

    #[test]
    fn schema_v5_migration_adds_snippet_tables_without_changing_clipboard_data() {
        let db = TempDb::new();
        Connection::open(&db.0)
            .unwrap()
            .execute_batch(
                "CREATE TABLE clipboard_history (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     text TEXT NOT NULL UNIQUE,
                     byte_len INTEGER NOT NULL CHECK (byte_len > 0),
                     captured_at INTEGER NOT NULL DEFAULT 0,
                     is_pinned INTEGER NOT NULL DEFAULT 0
                 );
                 INSERT INTO clipboard_history (text, byte_len, captured_at, is_pinned)
                 VALUES ('keep existing', 13, 2000000000, 1);
                 CREATE TABLE preferences (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO preferences VALUES ('clipboard_capture_enabled', '1');
                 PRAGMA user_version = 5;",
            )
            .unwrap();

        let history = open(&db.0);
        assert_eq!(history.entries().unwrap()[0].text, "keep existing");
        assert!(history.capture_enabled().unwrap());
        assert!(history.snippets().unwrap().is_empty());
        assert_eq!(
            history
                .connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            SCHEMA_VERSION
        );
    }

    #[test]
    fn schema_v6_migration_preserves_snippets_and_uses_updated_time_as_created_time() {
        let db = TempDb::new();
        Connection::open(&db.0)
            .unwrap()
            .execute_batch(
                "CREATE TABLE clipboard_history (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     text TEXT NOT NULL UNIQUE,
                     byte_len INTEGER NOT NULL CHECK (byte_len > 0),
                     captured_at INTEGER NOT NULL DEFAULT 0,
                     is_pinned INTEGER NOT NULL DEFAULT 0
                 );
                 CREATE TABLE preferences (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 CREATE TABLE applications (
                     id INTEGER PRIMARY KEY, app_name TEXT NOT NULL UNIQUE,
                     display_name TEXT NOT NULL, description TEXT,
                     user_defined INTEGER NOT NULL DEFAULT 0,
                     usage_count INTEGER NOT NULL DEFAULT 0, legacy_id INTEGER
                 );
                 CREATE TABLE shortcuts (
                     id INTEGER PRIMARY KEY,
                     app_id INTEGER NOT NULL REFERENCES applications(id) ON DELETE CASCADE,
                     keys_storage TEXT NOT NULL, description TEXT NOT NULL, category TEXT,
                     user_defined INTEGER NOT NULL DEFAULT 0, default_keys TEXT NOT NULL,
                     usage_count INTEGER NOT NULL DEFAULT 0, starred INTEGER NOT NULL DEFAULT 0,
                     legacy_id INTEGER, UNIQUE (app_id, legacy_id)
                 );
                 CREATE TABLE snippets (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     title TEXT NOT NULL, content TEXT NOT NULL, updated_at INTEGER NOT NULL
                 );
                 CREATE TABLE snippet_tags (
                     snippet_id INTEGER NOT NULL REFERENCES snippets(id) ON DELETE CASCADE,
                     tag TEXT NOT NULL, normalized_tag TEXT NOT NULL,
                     PRIMARY KEY (snippet_id, normalized_tag)
                 );
                 INSERT INTO snippets (title, content, updated_at)
                 VALUES ('Existing', 'Preserve me', 12345);
                 PRAGMA user_version = 6;",
            )
            .unwrap();

        let history = open(&db.0);
        let snippet = history.snippets().unwrap().remove(0);
        assert_eq!(snippet.title, "Existing");
        assert_eq!(snippet.content, "Preserve me");
        assert_eq!(snippet.created_at, 12345);
        assert_eq!(snippet.updated_at, 12345);
    }

    #[test]
    fn schema_v7_migration_backfills_content_kinds_for_clipboard_and_snippets() {
        let db = TempDb::new();
        Connection::open(&db.0)
            .unwrap()
            .execute_batch(
                "CREATE TABLE clipboard_history (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     text TEXT NOT NULL UNIQUE,
                     byte_len INTEGER NOT NULL CHECK (byte_len > 0),
                     captured_at INTEGER NOT NULL DEFAULT 0,
                     is_pinned INTEGER NOT NULL DEFAULT 0
                 );
                 INSERT INTO clipboard_history (text, byte_len, captured_at, is_pinned)
                 VALUES ('plain text', 10, 2000000000, 0);
                 INSERT INTO clipboard_history (text, byte_len, captured_at, is_pinned)
                 VALUES ('{\"ok\": true}', 12, 2000000000, 0);
                 CREATE TABLE snippets (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     title TEXT NOT NULL, content TEXT NOT NULL,
                     created_at INTEGER NOT NULL DEFAULT 0,
                     updated_at INTEGER NOT NULL
                 );
                 CREATE TABLE snippet_tags (
                     snippet_id INTEGER NOT NULL REFERENCES snippets(id) ON DELETE CASCADE,
                     tag TEXT NOT NULL, normalized_tag TEXT NOT NULL,
                     PRIMARY KEY (snippet_id, normalized_tag)
                 );
                 INSERT INTO snippets (title, content, created_at, updated_at)
                 VALUES ('Code snippet', 'fn main() {}', 10, 10);
                 INSERT INTO snippets (title, content, created_at, updated_at)
                 VALUES ('JSON snippet', '{\"a\": 1}', 20, 20);
                 PRAGMA user_version = 7;",
            )
            .unwrap();

        let history = open(&db.0);
        let entries = history.entries().unwrap();
        assert_eq!(entries[0].text, "{\"ok\": true}");
        assert_eq!(entries[0].kind, ContentKind::Json);
        assert_eq!(entries[1].text, "plain text");
        assert_eq!(entries[1].kind, ContentKind::PlainText);
        let snippets = history.snippets().unwrap();
        assert_eq!(snippets[0].title, "JSON snippet");
        assert_eq!(snippets[0].kind, ContentKind::Json);
        assert_eq!(snippets[1].title, "Code snippet");
        assert_eq!(snippets[1].kind, ContentKind::Code);
        let code_id = snippets
            .iter()
            .find(|snippet| snippet.title == "Code snippet")
            .unwrap()
            .id;
        let stored: String = history
            .connection
            .query_row(
                "SELECT content_kind FROM snippets WHERE id = ?1",
                [code_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, "code");
    }

    #[test]
    fn schema_v8_migration_encrypts_rows_and_scrubs_plaintext_from_the_database() {
        const CLIPBOARD_MARKER: &str = "clipboard-secret-marker-9f3a";
        const TITLE_MARKER: &str = "snippet-title-secret-marker-9f3a";
        const CONTENT_MARKER: &str = "snippet-content-secret-marker-9f3a";
        const TAG_MARKER: &str = "tag-secret-marker-9f3a";
        let db = TempDb::new();
        Connection::open(&db.0)
            .unwrap()
            .execute_batch(&format!(
                "CREATE TABLE clipboard_history (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     text TEXT NOT NULL UNIQUE,
                     byte_len INTEGER NOT NULL CHECK (byte_len > 0),
                     captured_at INTEGER NOT NULL DEFAULT 0,
                     is_pinned INTEGER NOT NULL DEFAULT 0,
                     content_kind TEXT NOT NULL DEFAULT 'text'
                 );
                 CREATE TABLE preferences (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 INSERT INTO preferences VALUES ('clipboard_capture_enabled', '1');
                 CREATE TABLE snippets (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     title TEXT NOT NULL,
                     content TEXT NOT NULL,
                     created_at INTEGER NOT NULL DEFAULT 0,
                     updated_at INTEGER NOT NULL,
                     content_kind TEXT NOT NULL DEFAULT 'text'
                 );
                 CREATE TABLE snippet_tags (
                     snippet_id INTEGER NOT NULL REFERENCES snippets(id) ON DELETE CASCADE,
                     tag TEXT NOT NULL,
                     normalized_tag TEXT NOT NULL,
                     PRIMARY KEY (snippet_id, normalized_tag)
                 );
                 CREATE INDEX idx_snippets_updated_at ON snippets(updated_at DESC, id DESC);
                 INSERT INTO clipboard_history
                     (id, text, byte_len, captured_at, is_pinned, content_kind)
                 VALUES (7, '{CLIPBOARD_MARKER}', {}, 2000000000, 1, 'text');
                 INSERT INTO snippets
                     (id, title, content, created_at, updated_at, content_kind)
                 VALUES (3, '{TITLE_MARKER}', '{CONTENT_MARKER}', 10, 20, 'text');
                 INSERT INTO snippet_tags (snippet_id, tag, normalized_tag)
                 VALUES (3, '{TAG_MARKER}', 'tag-normalized-marker');
                 PRAGMA user_version = 8;",
                CLIPBOARD_MARKER.len()
            ))
            .unwrap();

        let history = open(&db.0);
        let entries = history.entries().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, 7);
        assert_eq!(entries[0].text, CLIPBOARD_MARKER);
        assert!(entries[0].pinned);
        let snippets = history.snippets().unwrap();
        assert_eq!(snippets.len(), 1);
        assert_eq!(snippets[0].id, 3);
        assert_eq!(snippets[0].title, TITLE_MARKER);
        assert_eq!(snippets[0].content, CONTENT_MARKER);
        assert_eq!(snippets[0].tags.len(), 1);
        assert_eq!(snippets[0].tags[0].name, TAG_MARKER);
        assert_eq!(snippets[0].tags[0].normalized, "tag-normalized-marker");
        assert!(history.capture_enabled().unwrap());
        assert_eq!(
            history
                .connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            SCHEMA_VERSION
        );
        let pending: i64 = history
            .connection
            .query_row(
                "SELECT COUNT(*) FROM preferences WHERE key = ?1",
                [SCRUB_PENDING_KEY],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(pending, 0);

        let raw = std::fs::read(&db.0).unwrap();
        for marker in [CLIPBOARD_MARKER, TITLE_MARKER, CONTENT_MARKER, TAG_MARKER] {
            assert!(
                !raw.windows(marker.len())
                    .any(|bytes| bytes == marker.as_bytes()),
                "plaintext marker remained in database: {marker}"
            );
        }
        drop(history);

        let mut reopened = open(&db.0);
        assert!(reopened.save_text("after migration").unwrap());
        let next_id = reopened
            .entries()
            .unwrap()
            .into_iter()
            .find(|entry| entry.text == "after migration")
            .unwrap()
            .id;
        assert!(next_id > 7);
    }

    #[test]
    fn schema_v9_migration_adds_application_icons_without_touching_local_profiles() {
        let db = TempDb::new();
        let history = open(&db.0);
        let profile_id = history
            .create_catalog_profile("keep-me.exe", "Keep me")
            .unwrap();
        drop(history);

        Connection::open(&db.0)
            .unwrap()
            .execute_batch(
                "DROP TABLE application_icons;
                 DROP TABLE buddybar_scripts;
                 DROP TABLE clipboard_history;
                 CREATE TABLE clipboard_history (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     text_cipher BLOB NOT NULL,
                     byte_len INTEGER NOT NULL CHECK (byte_len > 0),
                     captured_at INTEGER NOT NULL DEFAULT 0,
                     is_pinned INTEGER NOT NULL DEFAULT 0,
                     content_kind TEXT NOT NULL DEFAULT 'text'
                 );
                 PRAGMA user_version = 9;",
            )
            .unwrap();

        let migrated = open(&db.0);
        assert_eq!(
            migrated
                .catalog_profile("keep-me.exe")
                .unwrap()
                .unwrap()
                .name,
            "Keep me"
        );
        assert!(
            migrated
                .store_uploaded_icon(profile_id, b"png")
                .unwrap()
                .is_some()
        );
        assert_eq!(
            migrated
                .connection
                .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            SCHEMA_VERSION
        );
    }

    #[test]
    fn schema_v10_migration_preserves_encrypted_text_entries() {
        let db = TempDb::new();
        let cipher = test_cipher();
        let sealed = cipher
            .seal("migrated text", crypto::CLIPBOARD_TEXT)
            .unwrap();
        let connection = Connection::open(&db.0).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE clipboard_history (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     text_cipher BLOB NOT NULL,
                     byte_len INTEGER NOT NULL CHECK (byte_len > 0),
                     captured_at INTEGER NOT NULL DEFAULT 0,
                     is_pinned INTEGER NOT NULL DEFAULT 0,
                     content_kind TEXT NOT NULL DEFAULT 'text'
                 );
                 CREATE TABLE preferences (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 PRAGMA user_version = 10;",
            )
            .unwrap();
        connection
            .execute(
                "INSERT INTO clipboard_history
                 (id, text_cipher, byte_len, captured_at, is_pinned, content_kind)
                 VALUES (7, ?1, ?2, 2000000000, 1, 'text')",
                params![sealed, "migrated text".len() as i64],
            )
            .unwrap();
        drop(connection);

        let mut history = open(&db.0);
        let entries = history.entries().unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, 7);
        assert_eq!(entries[0].text, "migrated text");
        assert_eq!(entries[0].image, None);
        assert!(entries[0].pinned);
        let version: i64 = history
            .connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let png = header_png(16, 16, 32);
        assert!(history.save_image(&png).unwrap());
        assert_eq!(history.image_png(8).unwrap().unwrap(), png);
        let entries = history.entries().unwrap();
        assert_eq!(
            entries
                .iter()
                .find(|entry| entry.image.is_some())
                .unwrap()
                .image
                .unwrap()
                .width,
            16
        );
    }
}
