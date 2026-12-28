use std::{
    collections::HashMap,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::clipboard::{
    ClipboardRules, ContentKind, EditTextError, ImageInfo, LimitImpact, LimitKind, dedup_key,
    detect_kind, expiration_cutoff, image_info, should_capture, should_capture_image,
    validate_edit_text,
};
use crate::crypto::{self, Cipher};
use crate::snippets::{Draft, Tag};

const TIMESTAMP_SCHEMA_VERSION: i64 = 4;
const PINNED_SCHEMA_VERSION: i64 = 5;
const SNIPPET_SCHEMA_VERSION: i64 = 6;
const SNIPPET_CREATED_AT_SCHEMA_VERSION: i64 = 7;
const CONTENT_KIND_SCHEMA_VERSION: i64 = 8;
const ENCRYPTED_SCHEMA_VERSION: i64 = 9;
const ICONS_SCHEMA_VERSION: i64 = 10;
const IMAGE_SCHEMA_VERSION: i64 = 11;
const SCRIPTS_SCHEMA_VERSION: i64 = 12;
const EXPANSIONS_SCHEMA_VERSION: i64 = 13;
const SCRIPT_LANGUAGES_SCHEMA_VERSION: i64 = 14;
const SCRIPT_ALIAS_SCHEMA_VERSION: i64 = 15;
const SCHEMA_VERSION: i64 = SCRIPT_ALIAS_SCHEMA_VERSION;
const SCRUB_PENDING_KEY: &str = "encryption_scrub_pending";

pub(crate) const fn encrypted_schema_version() -> i64 {
    ENCRYPTED_SCHEMA_VERSION
}

pub(crate) struct History {
    connection: Connection,
    path: std::path::PathBuf,
    cipher: Cipher,
    rules: ClipboardRules,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct HistoryStats {
    pub(crate) entries: usize,
    pub(crate) bytes: i64,
    pub(crate) pinned: usize,
}

fn crypto_error(error: crypto::CryptoError) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(error))
}

fn ai_key_location(provider: crate::ai::AiProvider) -> (&'static str, &'static [u8]) {
    match provider {
        crate::ai::AiProvider::OpenAi => {
            (crate::settings::AI_OPENAI_API_KEY_KEY, crypto::AI_API_KEY)
        }
        crate::ai::AiProvider::OpenCodeGo => (
            crate::settings::AI_OPENCODE_API_KEY_KEY,
            crypto::AI_OPENCODE_API_KEY,
        ),
        crate::ai::AiProvider::Claude => (
            crate::settings::AI_CLAUDE_API_KEY_KEY,
            crypto::AI_CLAUDE_API_KEY,
        ),
        crate::ai::AiProvider::Gemini => (
            crate::settings::AI_GEMINI_API_KEY_KEY,
            crypto::AI_GEMINI_API_KEY,
        ),
    }
}

fn encode_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    fn nibble(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| Some((nibble(pair[0])? << 4) | nibble(pair[1])?))
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Entry {
    pub(crate) id: i64,
    /// Empty for image entries; use `image` to tell payloads apart.
    pub(crate) text: String,
    pub(crate) kind: ContentKind,
    pub(crate) image: Option<ImageInfo>,
    pub(crate) pinned: bool,
    pub(crate) captured_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Snippet {
    pub(crate) id: i64,
    pub(crate) title: String,
    pub(crate) content: String,
    pub(crate) kind: ContentKind,
    pub(crate) created_at: i64,
    pub(crate) updated_at: i64,
    pub(crate) tags: Vec<Tag>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BuddybarScript {
    pub(crate) id: i64,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) source: String,
    pub(crate) language: ScriptLanguage,
    pub(crate) approved: bool,
    pub(crate) api_approved: bool,
    pub(crate) folders: Vec<String>,
    pub(crate) alias: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ScriptLanguage {
    JavaScript,
    PowerShell,
}

impl ScriptLanguage {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::JavaScript => "js",
            Self::PowerShell => "ps",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct TextExpansion {
    pub(crate) id: i64,
    pub(crate) name: String,
    pub(crate) content: String,
}

pub(crate) const SAMPLE_SCRIPT: &str = r#"export async function main(args) {
  if (args.length === 0) {
    console.log("Uso: .exec sample <argomenti...>");
    return 0;
  }
  args.forEach((arg, index) => console.log(`${index}: ${arg}`));
  return 0;
}"#;

#[derive(Clone, Debug)]
pub(crate) struct SavedCapture {
    pub(crate) entry: Entry,
    pub(crate) removed_ids: Vec<i64>,
}

#[derive(Clone, Debug)]
pub(crate) struct TogglePinOutcome {
    pub(crate) pinned: Option<bool>,
    pub(crate) removed_ids: Vec<i64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum UpdateEntryOutcome {
    Updated(Entry),
    NotFound,
    Duplicate,
    Invalid,
    TooLarge,
    HistoryFull,
}

#[derive(Clone, Debug)]
pub(crate) struct CatalogProfile {
    pub(crate) id: i64,
    pub(crate) app_name: String,
    pub(crate) name: String,
    pub(crate) user_defined: bool,
    pub(crate) icon_revision: Option<i64>,
    pub(crate) shortcuts: Vec<CatalogShortcut>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum IconSource {
    Extracted,
    Uploaded,
}

#[derive(Clone, Debug)]
pub(crate) struct StoredIcon {
    pub(crate) png: Vec<u8>,
    pub(crate) source: IconSource,
}

#[derive(Clone, Debug)]
pub(crate) struct CatalogShortcut {
    pub(crate) id: i64,
    pub(crate) keys_storage: String,
    pub(crate) description: String,
    pub(crate) starred: bool,
    pub(crate) user_defined: bool,
    pub(crate) default_keys: String,
    pub(crate) usage_count: i64,
}

struct CapturePayload {
    kind: ContentKind,
    payload_kind: &'static str,
    sealed: Vec<u8>,
    byte_len: usize,
    image: Option<ImageInfo>,
    dedup: DedupKey,
    text: String,
    now: i64,
}

enum DedupKey {
    Text(String),
    Image(Vec<u8>),
}

impl History {
    pub(crate) fn open(path: impl AsRef<Path>, cipher: Cipher) -> rusqlite::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let connection = Connection::open(&path)?;
        connection.busy_timeout(Duration::from_millis(2_000))?;
        connection.pragma_update(None, "foreign_keys", "ON")?;
        let now = unix_time_seconds()?;
        let schema_version: i64 =
            connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if schema_version > SCHEMA_VERSION {
            return Err(rusqlite::Error::InvalidQuery);
        }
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

    pub(crate) fn set_rules(&mut self, rules: ClipboardRules) {
        self.rules = rules;
    }

    pub(crate) fn prune_expired_now(&self) -> rusqlite::Result<()> {
        Self::prune_expired_at(
            &self.connection,
            unix_time_seconds()?,
            self.rules.retention_seconds,
        )
    }

    pub(crate) fn preferences(&self) -> rusqlite::Result<HashMap<String, String>> {
        let mut statement = self
            .connection
            .prepare("SELECT key, value FROM preferences")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.collect()
    }

    pub(crate) fn set_preference(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT INTO preferences (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub(crate) fn ai_api_key(
        &self,
        provider: crate::ai::AiProvider,
    ) -> rusqlite::Result<Option<String>> {
        let (preference, context) = ai_key_location(provider);
        let stored: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM preferences WHERE key = ?1",
                [preference],
                |row| row.get(0),
            )
            .optional()?;
        let Some(stored) = stored else {
            return Ok(None);
        };
        let sealed = decode_hex(&stored).ok_or(rusqlite::Error::InvalidQuery)?;
        let key = self.cipher.open(&sealed, context).map_err(crypto_error)?;
        if key.trim().is_empty() {
            return Ok(None);
        }
        Ok(Some(key))
    }

    pub(crate) fn set_ai_api_key(
        &self,
        provider: crate::ai::AiProvider,
        key: Option<&str>,
    ) -> rusqlite::Result<()> {
        let (preference, context) = ai_key_location(provider);
        match key {
            Some(key) => {
                let sealed = self.cipher.seal(key, context).map_err(crypto_error)?;
                self.set_preference(preference, &encode_hex(&sealed))
            }
            None => {
                self.connection
                    .execute("DELETE FROM preferences WHERE key = ?1", [preference])?;
                Ok(())
            }
        }
    }

    pub(crate) fn ha_token(&self) -> rusqlite::Result<Option<String>> {
        let stored: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM preferences WHERE key = ?1",
                [crate::settings::HA_TOKEN_KEY],
                |row| row.get(0),
            )
            .optional()?;
        let Some(stored) = stored else {
            return Ok(None);
        };
        let sealed = decode_hex(&stored).ok_or(rusqlite::Error::InvalidQuery)?;
        let token = self
            .cipher
            .open(&sealed, crypto::HA_TOKEN)
            .map_err(crypto_error)?;
        if token.trim().is_empty() {
            return Ok(None);
        }
        Ok(Some(token))
    }

    pub(crate) fn set_ha_token(&self, token: Option<&str>) -> rusqlite::Result<()> {
        match token {
            Some(token) => {
                let sealed = self
                    .cipher
                    .seal(token, crypto::HA_TOKEN)
                    .map_err(crypto_error)?;
                self.set_preference(crate::settings::HA_TOKEN_KEY, &encode_hex(&sealed))
            }
            None => {
                self.connection.execute(
                    "DELETE FROM preferences WHERE key = ?1",
                    [crate::settings::HA_TOKEN_KEY],
                )?;
                Ok(())
            }
        }
    }

    pub(crate) fn ai_opencode_session(&self) -> rusqlite::Result<String> {
        let existing: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM preferences WHERE key = ?1",
                [crate::settings::AI_OPENCODE_SESSION_KEY],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(existing) = existing {
            let trimmed = existing.trim();
            if !trimmed.is_empty()
                && trimmed.len() <= 128
                && trimmed
                    .chars()
                    .all(|value| value.is_ascii_alphanumeric() || value == '-')
            {
                return Ok(trimmed.to_owned());
            }
        }
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| rusqlite::Error::InvalidQuery)?;
        let session = encode_hex(&bytes);
        self.set_preference(crate::settings::AI_OPENCODE_SESSION_KEY, &session)?;
        Ok(session)
    }

    pub(crate) fn history_stats(&self) -> rusqlite::Result<HistoryStats> {
        let now = unix_time_seconds()?;
        Self::prune_expired_at(&self.connection, now, self.rules.retention_seconds)?;
        let (entries, bytes, pinned) = self.connection.query_row(
            "SELECT COUNT(*), COALESCE(SUM(byte_len), 0),
                    COALESCE(SUM(CASE WHEN is_pinned != 0 THEN 1 ELSE 0 END), 0)
             FROM clipboard_history",
            [],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            },
        )?;
        Ok(HistoryStats {
            entries: entries as usize,
            bytes,
            pinned: pinned as usize,
        })
    }

    pub(crate) fn limit_impact(
        &self,
        kind: LimitKind,
        value: u32,
        now: i64,
    ) -> rusqlite::Result<LimitImpact> {
        let rows = Self::limit_removal_rows(&self.connection, kind, value, now)?;
        Self::limit_impact_from_rows(&self.connection, kind, value, &rows)
    }

    pub(crate) fn apply_clipboard_limit(
        &mut self,
        kind: LimitKind,
        value: u32,
        preference_key: &str,
        now: i64,
    ) -> rusqlite::Result<LimitImpact> {
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let rows = Self::limit_removal_rows(&transaction, kind, value, now)?;
        let impact = Self::limit_impact_from_rows(&transaction, kind, value, &rows)?;
        for (id, _) in &rows {
            transaction.execute("DELETE FROM clipboard_history WHERE id = ?1", [*id])?;
        }
        transaction.execute(
            "INSERT INTO preferences (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![preference_key, value.to_string()],
        )?;
        transaction.commit()?;
        Ok(impact)
    }

    fn limit_removal_rows(
        connection: &Connection,
        kind: LimitKind,
        value: u32,
        now: i64,
    ) -> rusqlite::Result<Vec<(i64, i64)>> {
        match kind {
            LimitKind::RetentionDays => {
                let cutoff = expiration_cutoff(now, i64::from(value) * 24 * 60 * 60);
                let mut statement = connection.prepare(
                    "SELECT id, byte_len FROM clipboard_history
                     WHERE is_pinned = 0 AND captured_at <= ?1
                     ORDER BY id ASC",
                )?;
                let rows = statement.query_map([cutoff], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
                })?;
                rows.collect()
            }
            LimitKind::MaxEntries => {
                let count: i64 =
                    connection.query_row("SELECT COUNT(*) FROM clipboard_history", [], |row| {
                        row.get(0)
                    })?;
                let excess = count - i64::from(value);
                if excess <= 0 {
                    return Ok(Vec::new());
                }
                let mut statement = connection.prepare(
                    "SELECT id, byte_len FROM clipboard_history
                     WHERE is_pinned = 0
                     ORDER BY id ASC LIMIT ?1",
                )?;
                let rows = statement.query_map([excess], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
                })?;
                rows.collect()
            }
            LimitKind::MaxHistoryMib => {
                let limit = i64::from(value) * 1024 * 1024;
                let mut total: i64 = connection.query_row(
                    "SELECT COALESCE(SUM(byte_len), 0) FROM clipboard_history",
                    [],
                    |row| row.get(0),
                )?;
                if total <= limit {
                    return Ok(Vec::new());
                }
                let mut statement = connection.prepare(
                    "SELECT id, byte_len FROM clipboard_history
                     WHERE is_pinned = 0
                     ORDER BY id ASC",
                )?;
                let candidates = statement
                    .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))?;
                let mut rows = Vec::new();
                for candidate in candidates {
                    let candidate = candidate?;
                    if total <= limit {
                        break;
                    }
                    total -= candidate.1;
                    rows.push(candidate);
                }
                Ok(rows)
            }
        }
    }

    fn limit_impact_from_rows(
        connection: &Connection,
        kind: LimitKind,
        value: u32,
        rows: &[(i64, i64)],
    ) -> rusqlite::Result<LimitImpact> {
        let (pinned_count, pinned_bytes): (i64, i64) = connection.query_row(
            "SELECT COALESCE(SUM(CASE WHEN is_pinned != 0 THEN 1 ELSE 0 END), 0),
                    COALESCE(SUM(CASE WHEN is_pinned != 0 THEN byte_len ELSE 0 END), 0)
             FROM clipboard_history",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let pinned_exceeded = match kind {
            LimitKind::RetentionDays => false,
            LimitKind::MaxEntries => pinned_count > i64::from(value),
            LimitKind::MaxHistoryMib => pinned_bytes > i64::from(value) * 1024 * 1024,
        };
        Ok(LimitImpact {
            removed_count: rows.len(),
            removed_bytes: rows.iter().map(|(_, bytes)| *bytes).sum(),
            pinned_exceeded,
        })
    }

    fn scrub_pending(connection: &Connection) -> rusqlite::Result<bool> {
        connection
            .query_row(
                "SELECT value FROM preferences WHERE key = ?1",
                [SCRUB_PENDING_KEY],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map(|value| value.as_deref() == Some("1"))
    }

    pub(crate) fn catalog_profile(
        &self,
        executable: &str,
    ) -> rusqlite::Result<Option<CatalogProfile>> {
        let app = self
            .connection
            .query_row(
                "SELECT id FROM applications WHERE app_name = ?1 COLLATE NOCASE",
                [executable],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        let Some(id) = app else {
            return Ok(None);
        };
        self.catalog_profile_by_id(id)
    }

    pub(crate) fn catalog_profile_by_id(
        &self,
        id: i64,
    ) -> rusqlite::Result<Option<CatalogProfile>> {
        let profile = self
            .connection
            .query_row(
                "SELECT app_name, display_name, user_defined,
                        (SELECT revision FROM application_icons WHERE app_id = applications.id)
                 FROM applications WHERE id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)? != 0,
                        row.get::<_, Option<i64>>(3)?,
                    ))
                },
            )
            .optional()?;
        let Some((app_name, name, user_defined, icon_revision)) = profile else {
            return Ok(None);
        };
        let mut statement = self.connection.prepare(
            "SELECT id, keys_storage, description, starred, user_defined, default_keys, usage_count
             FROM shortcuts WHERE app_id = ?1
             ORDER BY starred DESC, usage_count DESC, id",
        )?;
        let shortcuts = statement
            .query_map([id], |row| {
                Ok(CatalogShortcut {
                    id: row.get(0)?,
                    keys_storage: row.get(1)?,
                    description: row.get(2)?,
                    starred: row.get::<_, i64>(3)? != 0,
                    user_defined: row.get::<_, i64>(4)? != 0,
                    default_keys: row.get(5)?,
                    usage_count: row.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some(CatalogProfile {
            id,
            app_name,
            name,
            user_defined,
            icon_revision,
            shortcuts,
        }))
    }

    pub(crate) fn catalog_profiles(&self) -> rusqlite::Result<Vec<CatalogProfile>> {
        let mut statement = self
            .connection
            .prepare("SELECT id FROM applications ORDER BY display_name COLLATE NOCASE, id")?;
        let ids = statement
            .query_map([], |row| row.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter()
            .map(|id| {
                self.catalog_profile_by_id(id)?
                    .ok_or(rusqlite::Error::QueryReturnedNoRows)
            })
            .collect()
    }

    pub(crate) fn create_catalog_profile(
        &self,
        app_name: &str,
        display_name: &str,
    ) -> rusqlite::Result<i64> {
        self.connection.execute(
            "INSERT INTO applications
             (app_name, display_name, user_defined)
             VALUES (?1, ?2, 1)",
            params![app_name, display_name],
        )?;
        Ok(self.connection.last_insert_rowid())
    }

    pub(crate) fn update_catalog_profile(
        &self,
        id: i64,
        app_name: &str,
        display_name: &str,
    ) -> rusqlite::Result<bool> {
        Ok(self.connection.execute(
            "UPDATE applications SET app_name = ?1, display_name = ?2
             WHERE id = ?3",
            params![app_name, display_name, id],
        )? != 0)
    }

    pub(crate) fn remove_catalog_profile(&self, id: i64) -> rusqlite::Result<bool> {
        let transaction = self.connection.unchecked_transaction()?;
        let user_defined = transaction
            .query_row(
                "SELECT user_defined FROM applications WHERE id = ?1",
                [id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        if user_defined != Some(1) {
            return Ok(false);
        }
        transaction.execute("DELETE FROM shortcuts WHERE app_id = ?1", [id])?;
        let removed = transaction.execute("DELETE FROM applications WHERE id = ?1", [id])? != 0;
        transaction.commit()?;
        Ok(removed)
    }

    pub(crate) fn effective_icon(&self, app_id: i64) -> rusqlite::Result<Option<StoredIcon>> {
        self.connection
            .query_row(
                "SELECT CASE WHEN uploaded_png IS NOT NULL THEN 1 ELSE 0 END,
                        COALESCE(uploaded_png, auto_png)
                 FROM application_icons
                 WHERE app_id = ?1 AND (uploaded_png IS NOT NULL OR auto_png IS NOT NULL)",
                [app_id],
                |row| {
                    let source = if row.get::<_, i64>(0)? != 0 {
                        IconSource::Uploaded
                    } else {
                        IconSource::Extracted
                    };
                    Ok(StoredIcon {
                        png: row.get(1)?,
                        source,
                    })
                },
            )
            .optional()
    }

    pub(crate) fn auto_icon_png(&self, app_id: i64) -> rusqlite::Result<Option<Vec<u8>>> {
        self.connection
            .query_row(
                "SELECT auto_png FROM application_icons WHERE app_id = ?1",
                [app_id],
                |row| row.get::<_, Option<Vec<u8>>>(0),
            )
            .optional()
            .map(Option::flatten)
    }

    pub(crate) fn auto_icon_source(&self, app_id: i64) -> rusqlite::Result<Option<String>> {
        self.connection
            .query_row(
                "SELECT auto_source FROM application_icons WHERE app_id = ?1",
                [app_id],
                |row| row.get::<_, Option<String>>(0),
            )
            .optional()
            .map(Option::flatten)
    }

    pub(crate) fn store_auto_icon(
        &self,
        app_id: i64,
        png: &[u8],
        source: &str,
    ) -> rusqlite::Result<Option<i64>> {
        if !self.catalog_profile_exists(app_id)? {
            return Ok(None);
        }
        let now = unix_time_seconds()?;
        self.connection.execute(
            "INSERT INTO application_icons (app_id, auto_png, auto_source, revision, updated_at)
             VALUES (?1, ?2, ?3, 1, ?4)
             ON CONFLICT(app_id) DO UPDATE SET
                 auto_png = excluded.auto_png,
                 auto_source = excluded.auto_source,
                 updated_at = excluded.updated_at,
                 revision = application_icons.revision
                     + CASE WHEN application_icons.uploaded_png IS NULL THEN 1 ELSE 0 END",
            params![app_id, png, source, now],
        )?;
        self.icon_revision(app_id)
    }

    pub(crate) fn store_uploaded_icon(
        &self,
        app_id: i64,
        png: &[u8],
    ) -> rusqlite::Result<Option<i64>> {
        if !self.catalog_profile_exists(app_id)? {
            return Ok(None);
        }
        let now = unix_time_seconds()?;
        self.connection.execute(
            "INSERT INTO application_icons (app_id, uploaded_png, revision, updated_at)
             VALUES (?1, ?2, 1, ?3)
             ON CONFLICT(app_id) DO UPDATE SET
                 uploaded_png = excluded.uploaded_png,
                 revision = application_icons.revision + 1,
                 updated_at = excluded.updated_at",
            params![app_id, png, now],
        )?;
        self.icon_revision(app_id)
    }

    pub(crate) fn reset_uploaded_icon(&self, app_id: i64) -> rusqlite::Result<Option<StoredIcon>> {
        let transaction = self.connection.unchecked_transaction()?;
        let row = transaction
            .query_row(
                "SELECT auto_png FROM application_icons WHERE app_id = ?1",
                [app_id],
                |row| row.get::<_, Option<Vec<u8>>>(0),
            )
            .optional()?;
        let result = match row {
            Some(Some(auto_png)) => {
                transaction.execute(
                    "UPDATE application_icons
                     SET uploaded_png = NULL,
                         revision = revision + 1,
                         updated_at = ?2
                     WHERE app_id = ?1",
                    params![app_id, unix_time_seconds()?],
                )?;
                Some(StoredIcon {
                    png: auto_png,
                    source: IconSource::Extracted,
                })
            }
            Some(None) => {
                transaction.execute("DELETE FROM application_icons WHERE app_id = ?1", [app_id])?;
                None
            }
            None => None,
        };
        transaction.commit()?;
        Ok(result)
    }

    fn catalog_profile_exists(&self, app_id: i64) -> rusqlite::Result<bool> {
        self.connection
            .query_row("SELECT 1 FROM applications WHERE id = ?1", [app_id], |_| {
                Ok(())
            })
            .optional()
            .map(|value| value.is_some())
    }

    fn icon_revision(&self, app_id: i64) -> rusqlite::Result<Option<i64>> {
        self.connection
            .query_row(
                "SELECT revision FROM application_icons WHERE app_id = ?1",
                [app_id],
                |row| row.get(0),
            )
            .optional()
    }

    pub(crate) fn create_catalog_shortcut(
        &self,
        app_id: i64,
        keys_storage: &str,
        description: &str,
    ) -> rusqlite::Result<i64> {
        let inserted = self.connection.execute(
            "INSERT INTO shortcuts
             (app_id, keys_storage, description, user_defined, default_keys)
             SELECT ?1, ?2, ?3, 1, ?2
             WHERE EXISTS (SELECT 1 FROM applications WHERE id = ?1)",
            params![app_id, keys_storage, description],
        )?;
        if inserted == 0 {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
        Ok(self.connection.last_insert_rowid())
    }

    pub(crate) fn update_catalog_shortcut(
        &self,
        app_id: i64,
        shortcut_id: i64,
        keys_storage: &str,
        description: &str,
    ) -> rusqlite::Result<bool> {
        Ok(self.connection.execute(
            "UPDATE shortcuts SET keys_storage = ?1, description = ?2
             WHERE id = ?3 AND app_id = ?4",
            params![keys_storage, description, shortcut_id, app_id],
        )? != 0)
    }

    pub(crate) fn remove_catalog_shortcut(
        &self,
        app_id: i64,
        shortcut_id: i64,
    ) -> rusqlite::Result<bool> {
        Ok(self.connection.execute(
            "DELETE FROM shortcuts
             WHERE id = ?1 AND app_id = ?2 AND user_defined = 1",
            params![shortcut_id, app_id],
        )? != 0)
    }

    pub(crate) fn toggle_catalog_favorite(
        &self,
        app_id: i64,
        shortcut_id: i64,
    ) -> rusqlite::Result<Option<bool>> {
        let transaction = self.connection.unchecked_transaction()?;
        let starred = transaction
            .query_row(
                "SELECT starred FROM shortcuts WHERE id = ?1 AND app_id = ?2",
                params![shortcut_id, app_id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        let Some(starred) = starred else {
            return Ok(None);
        };
        let starred = starred == 0;
        transaction.execute(
            "UPDATE shortcuts SET starred = ?1 WHERE id = ?2 AND app_id = ?3",
            params![starred, shortcut_id, app_id],
        )?;
        transaction.commit()?;
        Ok(Some(starred))
    }

    pub(crate) fn restore_catalog_default_keys(
        &self,
        app_id: i64,
        shortcut_id: i64,
    ) -> rusqlite::Result<Option<bool>> {
        let transaction = self.connection.unchecked_transaction()?;
        let keys = transaction
            .query_row(
                "SELECT keys_storage, default_keys FROM shortcuts
                 WHERE id = ?1 AND app_id = ?2",
                params![shortcut_id, app_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()?;
        let Some((current, default)) = keys else {
            return Ok(None);
        };
        let changed = current != default;
        if changed {
            transaction.execute(
                "UPDATE shortcuts SET keys_storage = ?1 WHERE id = ?2 AND app_id = ?3",
                params![default, shortcut_id, app_id],
            )?;
        }
        transaction.commit()?;
        Ok(Some(changed))
    }

    pub(crate) fn record_catalog_usage(
        &self,
        app_id: i64,
        shortcut_id: i64,
    ) -> rusqlite::Result<bool> {
        let transaction = self.connection.unchecked_transaction()?;
        if transaction.execute(
            "UPDATE shortcuts SET usage_count = usage_count + 1
             WHERE id = ?1 AND app_id = ?2",
            params![shortcut_id, app_id],
        )? == 0
        {
            return Ok(false);
        }
        transaction.execute(
            "UPDATE applications SET usage_count = usage_count + 1 WHERE id = ?1",
            [app_id],
        )?;
        transaction.commit()?;
        Ok(true)
    }

    pub(crate) fn capture_enabled(&self) -> rusqlite::Result<bool> {
        self.connection
            .query_row(
                "SELECT value FROM preferences WHERE key = 'clipboard_capture_enabled'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map(|value| value.as_deref() == Some("1"))
    }

    pub(crate) fn set_capture_enabled(&self, enabled: bool) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT INTO preferences (key, value)
             VALUES ('clipboard_capture_enabled', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [if enabled { "1" } else { "0" }],
        )?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn save_text(&mut self, text: &str) -> rusqlite::Result<bool> {
        Ok(self.capture_text(text)?.is_some())
    }

    #[cfg(test)]
    fn save_text_at(&mut self, text: &str, now: i64) -> rusqlite::Result<bool> {
        Ok(self.capture_text_at(text, now)?.is_some())
    }

    pub(crate) fn capture_text(&mut self, text: &str) -> rusqlite::Result<Option<SavedCapture>> {
        if !should_capture(true, false, text) {
            return Ok(None);
        }
        self.capture_text_at(text, unix_time_seconds()?)
    }

    fn capture_text_at(&mut self, text: &str, now: i64) -> rusqlite::Result<Option<SavedCapture>> {
        if !should_capture(true, false, text) {
            return Ok(None);
        }
        let kind = detect_kind(text);
        let sealed = self
            .cipher
            .seal(text, crypto::CLIPBOARD_TEXT)
            .map_err(crypto_error)?;
        self.capture_payload_at(CapturePayload {
            kind,
            payload_kind: "text",
            sealed,
            byte_len: text.len(),
            image: None,
            dedup: DedupKey::Text(dedup_key(text)),
            text: text.to_owned(),
            now,
        })
    }

    #[cfg(test)]
    pub(crate) fn save_image(&mut self, png: &[u8]) -> rusqlite::Result<bool> {
        Ok(self.capture_image(png)?.is_some())
    }

    fn capture_image_at(&mut self, png: &[u8], now: i64) -> rusqlite::Result<Option<SavedCapture>> {
        let Some(info) = image_info(png) else {
            return Ok(None);
        };
        let sealed = self
            .cipher
            .seal_bytes(png, crypto::CLIPBOARD_IMAGE)
            .map_err(crypto_error)?;
        self.capture_payload_at(CapturePayload {
            kind: ContentKind::PlainText,
            payload_kind: "image",
            sealed,
            byte_len: png.len(),
            image: Some(info),
            dedup: DedupKey::Image(png.to_vec()),
            text: String::new(),
            now,
        })
    }

    pub(crate) fn capture_image(&mut self, png: &[u8]) -> rusqlite::Result<Option<SavedCapture>> {
        if !should_capture_image(true, false, png) {
            return Ok(None);
        }
        self.capture_image_at(png, unix_time_seconds()?)
    }

    fn capture_payload_at(
        &mut self,
        payload: CapturePayload,
    ) -> rusqlite::Result<Option<SavedCapture>> {
        let CapturePayload {
            kind,
            payload_kind,
            sealed,
            byte_len,
            image,
            dedup,
            text,
            now,
        } = payload;
        let mut removed_ids =
            Self::expired_ids(&self.connection, now, self.rules.retention_seconds)?;
        Self::prune_expired_at(&self.connection, now, self.rules.retention_seconds)?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing = {
            let mut statement = transaction.prepare(
                "SELECT id, payload_kind, payload_cipher, is_pinned, byte_len
                 FROM clipboard_history",
            )?;
            statement
                .query_map([], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Vec<u8>>(2)?,
                        row.get::<_, i64>(3)? != 0,
                        row.get::<_, i64>(4)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let mut matching_ids = Vec::new();
        let mut pinned = false;
        let mut pinned_count = 0i64;
        let mut pinned_bytes = 0i64;
        for (id, existing_kind, existing_sealed, existing_pinned, existing_bytes) in existing {
            let matches = match (&dedup, existing_kind.as_str()) {
                (DedupKey::Text(key), "text") => {
                    let existing_text = self
                        .cipher
                        .open(&existing_sealed, crypto::CLIPBOARD_TEXT)
                        .map_err(crypto_error)?;
                    dedup_key(&existing_text) == key.as_str()
                }
                (DedupKey::Image(bytes), "image") => {
                    existing_bytes == bytes.len() as i64
                        && self
                            .cipher
                            .open_bytes(&existing_sealed, crypto::CLIPBOARD_IMAGE)
                            .map_err(crypto_error)?
                            .as_slice()
                            == bytes.as_slice()
                }
                _ => false,
            };
            if matches {
                matching_ids.push(id);
                pinned |= existing_pinned;
            } else if existing_pinned {
                pinned_count += 1;
                pinned_bytes += existing_bytes;
            }
        }
        if pinned_count + 1 > self.rules.max_entries as i64
            || pinned_bytes + byte_len as i64 > self.rules.max_history_bytes as i64
        {
            return Ok(None);
        }
        for id in &matching_ids {
            transaction.execute("DELETE FROM clipboard_history WHERE id = ?1", [*id])?;
        }
        removed_ids.extend(matching_ids);
        transaction.execute(
            "INSERT INTO clipboard_history
             (payload_kind, payload_cipher, byte_len, captured_at, is_pinned, content_kind,
              image_width, image_height)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                payload_kind,
                sealed,
                byte_len as i64,
                now,
                pinned,
                kind.storage_key(),
                image.map(|info| i64::from(info.width)),
                image.map(|info| i64::from(info.height)),
            ],
        )?;
        let id = transaction.last_insert_rowid();

        loop {
            let count: i64 =
                transaction.query_row("SELECT COUNT(*) FROM clipboard_history", [], |row| {
                    row.get(0)
                })?;
            if count <= self.rules.max_entries as i64 {
                break;
            }
            let Some(oldest) = transaction
                .query_row(
                    "SELECT id FROM clipboard_history WHERE is_pinned = 0
                     ORDER BY id ASC LIMIT 1",
                    [],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?
            else {
                return Ok(None);
            };
            transaction.execute("DELETE FROM clipboard_history WHERE id = ?1", [oldest])?;
            removed_ids.push(oldest);
        }

        loop {
            let total_bytes: i64 = transaction.query_row(
                "SELECT COALESCE(SUM(byte_len), 0) FROM clipboard_history",
                [],
                |row| row.get(0),
            )?;
            if total_bytes <= self.rules.max_history_bytes as i64 {
                break;
            }
            let Some(oldest) = transaction
                .query_row(
                    "SELECT id FROM clipboard_history WHERE is_pinned = 0
                     ORDER BY id ASC LIMIT 1",
                    [],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?
            else {
                return Ok(None);
            };
            transaction.execute("DELETE FROM clipboard_history WHERE id = ?1", [oldest])?;
            removed_ids.push(oldest);
        }
        let saved: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM clipboard_history WHERE id = ?1)",
            [id],
            |row| row.get(0),
        )?;
        transaction.commit()?;
        if !saved {
            return Ok(None);
        }
        Ok(Some(SavedCapture {
            entry: Entry {
                id,
                text,
                kind,
                image,
                pinned,
                captured_at: now,
            },
            removed_ids,
        }))
    }

    pub(crate) fn image_png(&self, id: i64) -> rusqlite::Result<Option<Vec<u8>>> {
        let sealed = self
            .connection
            .query_row(
                "SELECT payload_cipher FROM clipboard_history
                 WHERE id = ?1 AND payload_kind = 'image'",
                [id],
                |row| row.get::<_, Vec<u8>>(0),
            )
            .optional()?;
        sealed
            .map(|sealed| {
                self.cipher
                    .open_bytes(&sealed, crypto::CLIPBOARD_IMAGE)
                    .map_err(crypto_error)
            })
            .transpose()
    }

    pub(crate) fn entries(&self) -> rusqlite::Result<Vec<Entry>> {
        self.entries_at(unix_time_seconds()?)
    }

    fn entries_at(&self, now: i64) -> rusqlite::Result<Vec<Entry>> {
        Self::prune_expired_at(&self.connection, now, self.rules.retention_seconds)?;
        let cipher = &self.cipher;
        let mut statement = self.connection.prepare(&format!(
            "SELECT {ENTRY_COLUMNS} FROM clipboard_history
             ORDER BY is_pinned DESC, id DESC"
        ))?;
        statement
            .query_map([], |row| stored_entry(cipher, row))?
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn get(&self, id: i64) -> rusqlite::Result<Option<Entry>> {
        self.get_at(id, unix_time_seconds()?)
    }

    #[cfg(test)]
    fn get_at(&self, id: i64, now: i64) -> rusqlite::Result<Option<Entry>> {
        Self::prune_expired_at(&self.connection, now, self.rules.retention_seconds)?;
        let cipher = &self.cipher;
        self.connection
            .query_row(
                &format!("SELECT {ENTRY_COLUMNS} FROM clipboard_history WHERE id = ?1"),
                [id],
                |row| stored_entry(cipher, row),
            )
            .optional()
    }

    #[cfg(test)]
    pub(crate) fn toggle_pin(&self, id: i64) -> rusqlite::Result<Option<bool>> {
        self.toggle_pin_at(id, unix_time_seconds()?)
    }

    #[cfg(test)]
    fn toggle_pin_at(&self, id: i64, now: i64) -> rusqlite::Result<Option<bool>> {
        Ok(self.toggle_pin_tracked_at(id, now)?.pinned)
    }

    pub(crate) fn toggle_pin_tracked(&self, id: i64) -> rusqlite::Result<TogglePinOutcome> {
        self.toggle_pin_tracked_at(id, unix_time_seconds()?)
    }

    fn toggle_pin_tracked_at(&self, id: i64, now: i64) -> rusqlite::Result<TogglePinOutcome> {
        let removed_ids = Self::expired_ids(&self.connection, now, self.rules.retention_seconds)?;
        Self::prune_expired_at(&self.connection, now, self.rules.retention_seconds)?;
        let transaction = self.connection.unchecked_transaction()?;
        let pinned = transaction
            .query_row(
                "SELECT is_pinned FROM clipboard_history WHERE id = ?1",
                [id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        let Some(pinned) = pinned else {
            return Ok(TogglePinOutcome {
                pinned: None,
                removed_ids,
            });
        };
        let pinned = pinned == 0;
        transaction.execute(
            "UPDATE clipboard_history SET is_pinned = ?1 WHERE id = ?2",
            params![pinned, id],
        )?;
        transaction.commit()?;
        Ok(TogglePinOutcome {
            pinned: Some(pinned),
            removed_ids,
        })
    }

    pub(crate) fn update_entry_text(
        &mut self,
        id: i64,
        text: &str,
    ) -> rusqlite::Result<UpdateEntryOutcome> {
        if let Err(error) = validate_edit_text(text) {
            return Ok(match error {
                EditTextError::Empty => UpdateEntryOutcome::Invalid,
                EditTextError::TooLarge => UpdateEntryOutcome::TooLarge,
            });
        }
        let kind = detect_kind(text);
        let sealed = self
            .cipher
            .seal(text, crypto::CLIPBOARD_TEXT)
            .map_err(crypto_error)?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let target = transaction
            .query_row(
                "SELECT payload_kind, is_pinned, captured_at FROM clipboard_history WHERE id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)? != 0,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()?;
        let Some((payload_kind, pinned, captured_at)) = target else {
            return Ok(UpdateEntryOutcome::NotFound);
        };
        if payload_kind != "text" {
            return Ok(UpdateEntryOutcome::Invalid);
        }
        let others = {
            let mut statement = transaction.prepare(
                "SELECT id, payload_cipher FROM clipboard_history
                 WHERE id != ?1 AND payload_kind = 'text'",
            )?;
            statement
                .query_map([id], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?
        };
        let key = dedup_key(text);
        for (_, other_cipher) in others {
            let other_text = self
                .cipher
                .open(&other_cipher, crypto::CLIPBOARD_TEXT)
                .map_err(crypto_error)?;
            if dedup_key(&other_text) == key {
                return Ok(UpdateEntryOutcome::Duplicate);
            }
        }
        let other_bytes: i64 = transaction.query_row(
            "SELECT COALESCE(SUM(byte_len), 0) FROM clipboard_history WHERE id != ?1",
            [id],
            |row| row.get(0),
        )?;
        if other_bytes.saturating_add(text.len() as i64) > self.rules.max_history_bytes as i64 {
            return Ok(UpdateEntryOutcome::HistoryFull);
        }
        transaction.execute(
            "UPDATE clipboard_history
             SET payload_cipher = ?1, byte_len = ?2, content_kind = ?3
             WHERE id = ?4",
            params![sealed, text.len() as i64, kind.storage_key(), id],
        )?;
        transaction.commit()?;
        Ok(UpdateEntryOutcome::Updated(Entry {
            id,
            text: text.to_owned(),
            kind,
            image: None,
            pinned,
            captured_at,
        }))
    }

    fn expired_ids(
        connection: &Connection,
        now: i64,
        retention_seconds: i64,
    ) -> rusqlite::Result<Vec<i64>> {
        let mut statement = connection.prepare(
            "SELECT id FROM clipboard_history WHERE captured_at <= ?1 AND is_pinned = 0",
        )?;
        statement
            .query_map([expiration_cutoff(now, retention_seconds)], |row| {
                row.get(0)
            })?
            .collect()
    }

    fn prune_expired_at(
        connection: &Connection,
        now: i64,
        retention_seconds: i64,
    ) -> rusqlite::Result<()> {
        connection.execute(
            "DELETE FROM clipboard_history WHERE captured_at <= ?1 AND is_pinned = 0",
            [expiration_cutoff(now, retention_seconds)],
        )?;
        Ok(())
    }

    fn merge_duplicate_history(connection: &Connection, cipher: &Cipher) -> rusqlite::Result<()> {
        let mut seen: HashMap<HistoryKey, (i64, bool)> = HashMap::new();
        let mut deletes = Vec::new();
        let mut pin_ids = Vec::new();
        {
            let mut statement = connection.prepare(
                "SELECT id, payload_kind, payload_cipher, is_pinned FROM clipboard_history
                 ORDER BY id DESC",
            )?;
            let rows = statement.query_map([], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Vec<u8>>(2)?,
                    row.get::<_, i64>(3)? != 0,
                ))
            })?;
            for row in rows {
                let (id, payload_kind, sealed, pinned) = row?;
                let key = if payload_kind == "image" {
                    HistoryKey::Image(
                        cipher
                            .open_bytes(&sealed, crypto::CLIPBOARD_IMAGE)
                            .map_err(crypto_error)?,
                    )
                } else {
                    let text = cipher
                        .open(&sealed, crypto::CLIPBOARD_TEXT)
                        .map_err(crypto_error)?;
                    HistoryKey::Text(dedup_key(&text))
                };
                if let Some((kept_id, kept_pinned)) = seen.get_mut(&key) {
                    if pinned && !*kept_pinned {
                        *kept_pinned = true;
                        pin_ids.push(*kept_id);
                    }
                    deletes.push(id);
                } else {
                    seen.insert(key, (id, pinned));
                }
            }
        }
        if deletes.is_empty() {
            return Ok(());
        }
        let transaction = connection.unchecked_transaction()?;
        for id in pin_ids {
            transaction.execute(
                "UPDATE clipboard_history SET is_pinned = 1 WHERE id = ?1",
                [id],
            )?;
        }
        for id in deletes {
            transaction.execute("DELETE FROM clipboard_history WHERE id = ?1", [id])?;
        }
        transaction.commit()
    }

    pub(crate) fn clear_unpinned_history(&self) -> rusqlite::Result<usize> {
        Self::prune_expired_at(
            &self.connection,
            unix_time_seconds()?,
            self.rules.retention_seconds,
        )?;
        self.connection
            .execute("DELETE FROM clipboard_history WHERE is_pinned = 0", [])
    }

    pub(crate) fn remove(&self, id: i64) -> rusqlite::Result<bool> {
        Ok(self
            .connection
            .execute("DELETE FROM clipboard_history WHERE id = ?1", [id])?
            != 0)
    }

    pub(crate) fn buddybar_scripts(&self) -> rusqlite::Result<Vec<BuddybarScript>> {
        let mut statement = self.connection.prepare(
            "SELECT id, name, description, source_cipher, language, approved, api_approved, folders,
                    alias
             FROM buddybar_scripts ORDER BY name COLLATE NOCASE",
        )?;
        statement
            .query_map([], |row| {
                let source: Vec<u8> = row.get(3)?;
                Ok(BuddybarScript {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    description: row.get(2)?,
                    source: self
                        .cipher
                        .open(&source, crypto::SCRIPT_SOURCE)
                        .map_err(crypto_error)?,
                    language: match row.get::<_, String>(4)?.as_str() {
                        "js" => ScriptLanguage::JavaScript,
                        "ps" => ScriptLanguage::PowerShell,
                        _ => return Err(rusqlite::Error::InvalidQuery),
                    },
                    approved: row.get::<_, bool>(5)?,
                    api_approved: row.get::<_, bool>(6)?,
                    folders: serde_json::from_str(&row.get::<_, String>(7)?).map_err(|error| {
                        rusqlite::Error::FromSqlConversionFailure(
                            7,
                            rusqlite::types::Type::Text,
                            Box::new(error),
                        )
                    })?,
                    alias: row.get(8)?,
                })
            })?
            .collect()
    }

    pub(crate) fn buddybar_script_aliases(&self) -> rusqlite::Result<Vec<(i64, String)>> {
        let mut statement = self.connection.prepare(
            "SELECT id, alias FROM buddybar_scripts
             WHERE alias IS NOT NULL AND alias <> ''
             ORDER BY name COLLATE NOCASE",
        )?;
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn save_buddybar_script(
        &self,
        id: Option<i64>,
        name: &str,
        description: &str,
        source: &str,
    ) -> rusqlite::Result<Option<i64>> {
        self.save_typed_script(
            id,
            name,
            description,
            source,
            ScriptLanguage::JavaScript,
            None,
        )
    }

    pub(crate) fn save_typed_script(
        &self,
        id: Option<i64>,
        name: &str,
        description: &str,
        source: &str,
        language: ScriptLanguage,
        alias: Option<&str>,
    ) -> rusqlite::Result<Option<i64>> {
        let sealed = self
            .cipher
            .seal(source, crypto::SCRIPT_SOURCE)
            .map_err(crypto_error)?;
        if let Some(id) = id {
            let previous: Option<(Vec<u8>, String)> = self
                .connection
                .query_row(
                    "SELECT source_cipher, language FROM buddybar_scripts WHERE id = ?1",
                    [id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?;
            let unchanged = if let Some((ciphertext, previous_language)) = previous {
                previous_language == language.as_str()
                    && self
                        .cipher
                        .open(&ciphertext, crypto::SCRIPT_SOURCE)
                        .map_err(crypto_error)?
                        == source
            } else {
                false
            };
            let count = self.connection.execute(
                "UPDATE buddybar_scripts SET name = ?1, description = ?2, source_cipher = ?3,
                 language = ?4, approved = CASE WHEN ?5 THEN approved ELSE 0 END,
                 api_approved = CASE WHEN ?5 THEN api_approved ELSE 0 END,
                 folders = CASE WHEN ?5 THEN folders ELSE '[]' END, alias = ?7 WHERE id = ?6",
                params![
                    name,
                    description,
                    sealed,
                    language.as_str(),
                    unchanged,
                    id,
                    alias
                ],
            )?;
            Ok((count != 0).then_some(id))
        } else {
            self.connection.execute(
                "INSERT INTO buddybar_scripts (name, description, source_cipher, language, alias)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![name, description, sealed, language.as_str(), alias],
            )?;
            Ok(Some(self.connection.last_insert_rowid()))
        }
    }

    pub(crate) fn set_script_alias(&self, id: i64, alias: Option<&str>) -> rusqlite::Result<bool> {
        Ok(self.connection.execute(
            "UPDATE buddybar_scripts SET alias = ?1 WHERE id = ?2",
            params![alias, id],
        )? != 0)
    }

    pub(crate) fn delete_buddybar_script(&self, id: i64) -> rusqlite::Result<bool> {
        Ok(self
            .connection
            .execute("DELETE FROM buddybar_scripts WHERE id = ?1", [id])?
            != 0)
    }

    pub(crate) fn approve_script(&self, id: i64, folders: &[String]) -> rusqlite::Result<bool> {
        let folders = serde_json::to_string(folders)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
        Ok(self.connection.execute(
            "UPDATE buddybar_scripts SET approved = 1, api_approved = 1, folders = ?1 WHERE id = ?2",
            params![folders, id],
        )? != 0)
    }

    pub(crate) fn revoke_script_apis(&self, id: i64) -> rusqlite::Result<bool> {
        Ok(self.connection.execute(
            "UPDATE buddybar_scripts SET api_approved = 0, approved = 0, folders = '[]' WHERE id = ?1",
            [id],
        )? != 0)
    }

    pub(crate) fn text_expansions(&self) -> rusqlite::Result<Vec<TextExpansion>> {
        let mut statement = self.connection.prepare(
            "SELECT id, name, content_cipher FROM text_expansions ORDER BY name COLLATE NOCASE",
        )?;
        statement
            .query_map([], |row| {
                let ciphertext: Vec<u8> = row.get(2)?;
                Ok(TextExpansion {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    content: self
                        .cipher
                        .open(&ciphertext, crypto::EXPANSION_CONTENT)
                        .map_err(crypto_error)?,
                })
            })?
            .collect()
    }

    pub(crate) fn save_text_expansion(
        &self,
        id: Option<i64>,
        name: &str,
        content: &str,
    ) -> rusqlite::Result<Option<i64>> {
        let sealed = self
            .cipher
            .seal(content, crypto::EXPANSION_CONTENT)
            .map_err(crypto_error)?;
        if let Some(id) = id {
            let count = self.connection.execute(
                "UPDATE text_expansions SET name = ?1, content_cipher = ?2 WHERE id = ?3",
                params![name, sealed, id],
            )?;
            Ok((count != 0).then_some(id))
        } else {
            self.connection.execute(
                "INSERT INTO text_expansions (name, content_cipher) VALUES (?1, ?2)",
                params![name, sealed],
            )?;
            Ok(Some(self.connection.last_insert_rowid()))
        }
    }

    pub(crate) fn delete_text_expansion(&self, id: i64) -> rusqlite::Result<bool> {
        Ok(self
            .connection
            .execute("DELETE FROM text_expansions WHERE id = ?1", [id])?
            != 0)
    }

    pub(crate) fn snippets(&self) -> rusqlite::Result<Vec<Snippet>> {
        let cipher = &self.cipher;
        let mut statement = self.connection.prepare(
            "SELECT s.id, s.title_cipher, s.content_cipher, s.created_at, s.updated_at,
                    s.content_kind, t.tag_cipher, t.normalized_cipher
             FROM snippets s
             LEFT JOIN snippet_tags t ON t.snippet_id = s.id
             ORDER BY s.updated_at DESC, s.id DESC, t.tag_index",
        )?;
        let rows = statement.query_map([], |row| {
            let title_cipher: Vec<u8> = row.get(1)?;
            let content_cipher: Vec<u8> = row.get(2)?;
            Ok((
                row.get::<_, i64>(0)?,
                cipher
                    .open(&title_cipher, crypto::SNIPPET_TITLE)
                    .map_err(crypto_error)?,
                cipher
                    .open(&content_cipher, crypto::SNIPPET_CONTENT)
                    .map_err(crypto_error)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                stored_content_kind(row, 5)?,
                row.get::<_, Option<Vec<u8>>>(6)?,
                row.get::<_, Option<Vec<u8>>>(7)?,
            ))
        })?;
        let mut snippets: Vec<Snippet> = Vec::new();
        for row in rows {
            let (id, title, content, created_at, updated_at, kind, tag_cipher, normalized_cipher) =
                row?;
            if snippets.last().is_none_or(|snippet| snippet.id != id) {
                snippets.push(Snippet {
                    id,
                    title,
                    content,
                    kind,
                    created_at,
                    updated_at,
                    tags: Vec::new(),
                });
            }
            if let (Some(tag_cipher), Some(normalized_cipher)) = (tag_cipher, normalized_cipher) {
                let name = cipher
                    .open(&tag_cipher, crypto::SNIPPET_TAG)
                    .map_err(crypto_error)?;
                let normalized = cipher
                    .open(&normalized_cipher, crypto::SNIPPET_TAG_NORMALIZED)
                    .map_err(crypto_error)?;
                snippets
                    .last_mut()
                    .unwrap()
                    .tags
                    .push(Tag { name, normalized });
            }
        }
        for snippet in &mut snippets {
            snippet
                .tags
                .sort_by(|left, right| left.normalized.cmp(&right.normalized));
        }
        Ok(snippets)
    }

    pub(crate) fn create_snippet(&mut self, draft: &Draft) -> rusqlite::Result<Snippet> {
        self.save_snippet_at(None, draft, unix_time_millis()?)?
            .ok_or(rusqlite::Error::InvalidQuery)
    }

    pub(crate) fn update_snippet(
        &mut self,
        id: i64,
        draft: &Draft,
    ) -> rusqlite::Result<Option<Snippet>> {
        self.save_snippet_at(Some(id), draft, unix_time_millis()?)
    }

    fn save_snippet_at(
        &mut self,
        id: Option<i64>,
        draft: &Draft,
        now: i64,
    ) -> rusqlite::Result<Option<Snippet>> {
        let kind = detect_kind(&draft.content);
        let title_cipher = self
            .cipher
            .seal(&draft.title, crypto::SNIPPET_TITLE)
            .map_err(crypto_error)?;
        let content_cipher = self
            .cipher
            .seal(&draft.content, crypto::SNIPPET_CONTENT)
            .map_err(crypto_error)?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let (snippet_id, created_at) = if let Some(id) = id {
            if transaction.execute(
                "UPDATE snippets
                 SET title_cipher = ?1, content_cipher = ?2, content_kind = ?3, updated_at = ?4
                 WHERE id = ?5",
                params![title_cipher, content_cipher, kind.storage_key(), now, id],
            )? == 0
            {
                return Ok(None);
            }
            transaction.execute("DELETE FROM snippet_tags WHERE snippet_id = ?1", [id])?;
            let created_at = transaction.query_row(
                "SELECT created_at FROM snippets WHERE id = ?1",
                [id],
                |row| row.get(0),
            )?;
            (id, created_at)
        } else {
            (
                insert_new_snippet(
                    &self.cipher,
                    &transaction,
                    title_cipher,
                    content_cipher,
                    kind,
                    draft,
                    now,
                )?,
                now,
            )
        };
        if id.is_some() {
            insert_snippet_tags(&self.cipher, &transaction, snippet_id, &draft.tags)?;
        }
        transaction.commit()?;
        let mut tags = draft.tags.clone();
        tags.sort_by(|left, right| left.normalized.cmp(&right.normalized));
        Ok(Some(Snippet {
            id: snippet_id,
            title: draft.title.clone(),
            content: draft.content.clone(),
            kind,
            created_at,
            updated_at: now,
            tags,
        }))
    }

    pub(crate) fn insert_snippets(&mut self, drafts: &[Draft]) -> rusqlite::Result<usize> {
        let now = unix_time_millis()?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for draft in drafts {
            let kind = detect_kind(&draft.content);
            let title_cipher = self
                .cipher
                .seal(&draft.title, crypto::SNIPPET_TITLE)
                .map_err(crypto_error)?;
            let content_cipher = self
                .cipher
                .seal(&draft.content, crypto::SNIPPET_CONTENT)
                .map_err(crypto_error)?;
            insert_new_snippet(
                &self.cipher,
                &transaction,
                title_cipher,
                content_cipher,
                kind,
                draft,
                now,
            )?;
        }
        transaction.commit()?;
        Ok(drafts.len())
    }

    pub(crate) fn delete_snippet(&self, id: i64) -> rusqlite::Result<bool> {
        Ok(self
            .connection
            .execute("DELETE FROM snippets WHERE id = ?1", [id])?
            != 0)
    }
}

fn insert_new_snippet(
    cipher: &Cipher,
    transaction: &rusqlite::Transaction<'_>,
    title_cipher: Vec<u8>,
    content_cipher: Vec<u8>,
    kind: ContentKind,
    draft: &Draft,
    now: i64,
) -> rusqlite::Result<i64> {
    transaction.execute(
        "INSERT INTO snippets
         (title_cipher, content_cipher, content_kind, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4)",
        params![title_cipher, content_cipher, kind.storage_key(), now],
    )?;
    let snippet_id = transaction.last_insert_rowid();
    insert_snippet_tags(cipher, transaction, snippet_id, &draft.tags)?;
    Ok(snippet_id)
}

fn insert_snippet_tags(
    cipher: &Cipher,
    transaction: &rusqlite::Transaction<'_>,
    snippet_id: i64,
    tags: &[Tag],
) -> rusqlite::Result<()> {
    for (tag_index, tag) in tags.iter().enumerate() {
        let tag_cipher = cipher
            .seal(&tag.name, crypto::SNIPPET_TAG)
            .map_err(crypto_error)?;
        let normalized_cipher = cipher
            .seal(&tag.normalized, crypto::SNIPPET_TAG_NORMALIZED)
            .map_err(crypto_error)?;
        transaction.execute(
            "INSERT INTO snippet_tags
             (snippet_id, tag_index, tag_cipher, normalized_cipher)
             VALUES (?1, ?2, ?3, ?4)",
            params![snippet_id, tag_index as i64, tag_cipher, normalized_cipher],
        )?;
    }
    Ok(())
}

fn stored_content_kind(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<ContentKind> {
    let key: String = row.get(index)?;
    Ok(ContentKind::from_storage_key(&key).unwrap_or(ContentKind::PlainText))
}

#[derive(Eq, Hash, PartialEq)]
enum HistoryKey {
    Text(String),
    Image(Vec<u8>),
}

const ENTRY_COLUMNS: &str = "id, payload_kind, payload_cipher, is_pinned, content_kind,
    captured_at, image_width, image_height, byte_len";

fn stored_entry(cipher: &Cipher, row: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
    let payload_kind: String = row.get(1)?;
    let image = if payload_kind == "image" {
        Some(ImageInfo {
            width: row.get::<_, Option<i64>>(6)?.unwrap_or(0).max(0) as u32,
            height: row.get::<_, Option<i64>>(7)?.unwrap_or(0).max(0) as u32,
            byte_len: row.get::<_, i64>(8)?.max(0) as usize,
        })
    } else {
        None
    };
    let text = if image.is_none() {
        let sealed: Vec<u8> = row.get(2)?;
        cipher
            .open(&sealed, crypto::CLIPBOARD_TEXT)
            .map_err(crypto_error)?
    } else {
        String::new()
    };
    Ok(Entry {
        id: row.get(0)?,
        text,
        kind: if image.is_some() {
            ContentKind::PlainText
        } else {
            stored_content_kind(row, 4)?
        },
        image,
        pinned: row.get::<_, i64>(3)? != 0,
        captured_at: row.get(5)?,
    })
}

fn backfill_content_kinds(connection: &Connection) -> rusqlite::Result<()> {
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

fn migrate_to_encrypted(connection: &Connection, cipher: &Cipher) -> rusqlite::Result<()> {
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

fn unix_time_millis() -> rusqlite::Result<i64> {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?
        .as_millis();
    i64::try_from(millis).map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))
}

fn seed_default_catalog(connection: &Connection) -> rusqlite::Result<()> {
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

fn default_catalog_database() -> rusqlite::Result<Connection> {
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
        "../resources/java-defaults/V1_1__Insert_Shortcuts.sql"
    ))?;
    connection.execute_batch(include_str!(
        "../resources/java-defaults/V1_2__Add_Apps.sql"
    ))?;
    Ok(connection)
}

struct SeedApplication {
    id: i64,
    name: String,
    description: Option<String>,
    user_defined: bool,
    usage_count: i64,
}

struct SeedShortcut {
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

fn read_seed_applications(connection: &Connection) -> rusqlite::Result<Vec<SeedApplication>> {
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

fn read_seed_shortcuts(connection: &Connection) -> rusqlite::Result<Vec<SeedShortcut>> {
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
    use std::{
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;
    use crate::clipboard::{
        HISTORY_RETENTION_SECONDS, MAX_ENTRIES, MAX_ENTRY_BYTES, MAX_HISTORY_BYTES, matches_query,
    };
    use crate::history_cache::HistoryCache;

    struct TempDb(PathBuf);

    impl TempDb {
        fn new() -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            Self(std::env::temp_dir().join(format!(
                "shortcutbuddy-test-{}-{unique}.sqlite",
                std::process::id()
            )))
        }
    }

    impl Drop for TempDb {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
            let _ = std::fs::remove_file(self.0.with_extension("sqlite-wal"));
            let _ = std::fs::remove_file(self.0.with_extension("sqlite-shm"));
        }
    }

    const TEST_KEY: [u8; crypto::KEY_BYTES] = [9; crypto::KEY_BYTES];

    fn test_cipher() -> Cipher {
        Cipher::from_key(&TEST_KEY)
    }

    fn open(path: &std::path::Path) -> History {
        History::open(path, test_cipher()).unwrap()
    }

    #[test]
    fn ai_api_keys_are_encrypted_per_provider_and_can_be_removed() {
        use crate::ai::AiProvider;
        let openai_secret = "sk-test-openai-secret";
        let go_secret = "sk-test-opencode-secret";
        let db = TempDb::new();
        {
            let history = open(&db.0);
            assert_eq!(history.ai_api_key(AiProvider::OpenAi).unwrap(), None);
            assert_eq!(history.ai_api_key(AiProvider::OpenCodeGo).unwrap(), None);
            history
                .set_ai_api_key(AiProvider::OpenAi, Some(openai_secret))
                .unwrap();
            history
                .set_ai_api_key(AiProvider::OpenCodeGo, Some(go_secret))
                .unwrap();
            assert_eq!(
                history.ai_api_key(AiProvider::OpenAi).unwrap().as_deref(),
                Some(openai_secret)
            );
            assert_eq!(
                history
                    .ai_api_key(AiProvider::OpenCodeGo)
                    .unwrap()
                    .as_deref(),
                Some(go_secret)
            );
            let preferences = history.preferences().unwrap();
            for key in [
                crate::settings::AI_OPENAI_API_KEY_KEY,
                crate::settings::AI_OPENCODE_API_KEY_KEY,
            ] {
                let stored = preferences.get(key).unwrap();
                assert!(!stored.contains(openai_secret));
                assert!(!stored.contains(go_secret));
                assert!(!stored.is_empty());
            }
        }
        {
            let reopened = open(&db.0);
            assert_eq!(
                reopened.ai_api_key(AiProvider::OpenAi).unwrap().as_deref(),
                Some(openai_secret)
            );
            assert_eq!(
                reopened
                    .ai_api_key(AiProvider::OpenCodeGo)
                    .unwrap()
                    .as_deref(),
                Some(go_secret)
            );
        }
        {
            let wrong = History::open(&db.0, Cipher::from_key(&[7; crypto::KEY_BYTES])).unwrap();
            assert!(wrong.ai_api_key(AiProvider::OpenAi).is_err());
            assert!(wrong.ai_api_key(AiProvider::OpenCodeGo).is_err());
        }
        {
            let history = open(&db.0);
            history.set_ai_api_key(AiProvider::OpenAi, None).unwrap();
            assert_eq!(history.ai_api_key(AiProvider::OpenAi).unwrap(), None);
            assert_eq!(
                history
                    .ai_api_key(AiProvider::OpenCodeGo)
                    .unwrap()
                    .as_deref(),
                Some(go_secret)
            );
            assert!(
                !history
                    .preferences()
                    .unwrap()
                    .contains_key(crate::settings::AI_OPENAI_API_KEY_KEY)
            );
            history
                .set_ai_api_key(AiProvider::OpenCodeGo, None)
                .unwrap();
            assert_eq!(history.ai_api_key(AiProvider::OpenCodeGo).unwrap(), None);
        }
    }

    #[test]
    fn claude_api_key_is_encrypted_and_independent() {
        use crate::ai::AiProvider;
        let secret = "sk-ant-test-claude-secret";
        let db = TempDb::new();
        let history = open(&db.0);
        history
            .set_ai_api_key(AiProvider::Claude, Some(secret))
            .unwrap();
        assert_eq!(
            history.ai_api_key(AiProvider::Claude).unwrap().as_deref(),
            Some(secret)
        );
        assert_eq!(history.ai_api_key(AiProvider::OpenAi).unwrap(), None);
        let stored = history
            .preferences()
            .unwrap()
            .remove(crate::settings::AI_CLAUDE_API_KEY_KEY)
            .unwrap();
        assert!(!stored.contains(secret));
        assert!(!stored.is_empty());
        history.set_ai_api_key(AiProvider::Claude, None).unwrap();
        assert_eq!(history.ai_api_key(AiProvider::Claude).unwrap(), None);
    }

    #[test]
    fn gemini_api_key_is_encrypted_and_independent() {
        use crate::ai::AiProvider;
        let secret = "AIza-test-gemini-secret";
        let db = TempDb::new();
        let history = open(&db.0);
        history
            .set_ai_api_key(AiProvider::Gemini, Some(secret))
            .unwrap();
        assert_eq!(
            history.ai_api_key(AiProvider::Gemini).unwrap().as_deref(),
            Some(secret)
        );
        assert_eq!(history.ai_api_key(AiProvider::OpenAi).unwrap(), None);
        assert_eq!(history.ai_api_key(AiProvider::Claude).unwrap(), None);
        let stored = history
            .preferences()
            .unwrap()
            .remove(crate::settings::AI_GEMINI_API_KEY_KEY)
            .unwrap();
        assert!(!stored.contains(secret));
        assert!(!stored.is_empty());
        history.set_ai_api_key(AiProvider::Gemini, None).unwrap();
        assert_eq!(history.ai_api_key(AiProvider::Gemini).unwrap(), None);
    }

    #[test]
    fn home_assistant_token_is_encrypted_and_can_be_removed() {
        let secret = "eyJhbGciOiJIUzI1NiJ9.ha-test-secret";
        let db = TempDb::new();
        let history = open(&db.0);
        assert_eq!(history.ha_token().unwrap(), None);
        history.set_ha_token(Some(secret)).unwrap();
        assert_eq!(history.ha_token().unwrap().as_deref(), Some(secret));
        let stored = history
            .preferences()
            .unwrap()
            .remove(crate::settings::HA_TOKEN_KEY)
            .unwrap();
        assert!(!stored.contains(secret));
        history.set_ha_token(Some(secret)).unwrap();
        drop(history);
        let reopened = open(&db.0);
        assert_eq!(reopened.ha_token().unwrap().as_deref(), Some(secret));
        reopened.set_ha_token(None).unwrap();
        assert_eq!(reopened.ha_token().unwrap(), None);
    }

    #[test]
    fn opencode_session_is_generated_once_and_persists() {
        let db = TempDb::new();
        let first = {
            let history = open(&db.0);
            let session = history.ai_opencode_session().unwrap();
            assert_eq!(session.len(), 32);
            assert!(session.chars().all(|value| value.is_ascii_hexdigit()));
            assert_eq!(history.ai_opencode_session().unwrap(), session);
            session
        };
        let reopened = open(&db.0);
        assert_eq!(reopened.ai_opencode_session().unwrap(), first);
        reopened
            .set_preference(crate::settings::AI_OPENCODE_SESSION_KEY, "bad value!")
            .unwrap();
        let repaired = reopened.ai_opencode_session().unwrap();
        assert_ne!(repaired, "bad value!");
        assert_eq!(repaired.len(), 32);
    }

    #[test]
    fn text_expansions_survive_restart_without_plaintext_or_duplicates() {
        let db = TempDb::new();
        let history = open(&db.0);
        assert!(history.text_expansions().unwrap().is_empty());
        let id = history
            .save_text_expansion(None, "firma", "Saluti,\nArturo Iafrate")
            .unwrap()
            .unwrap();
        let ciphertext: Vec<u8> = history
            .connection
            .query_row(
                "SELECT content_cipher FROM text_expansions WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(
            !ciphertext
                .windows(b"Arturo".len())
                .any(|bytes| bytes == b"Arturo")
        );
        assert!(
            history
                .save_text_expansion(None, "FIRMA", "duplicato")
                .is_err()
        );
        history
            .save_text_expansion(Some(id), "firma2", "Testo modificato")
            .unwrap();
        drop(history);
        let history = open(&db.0);
        assert_eq!(
            history.text_expansions().unwrap(),
            vec![TextExpansion {
                id,
                name: "firma2".into(),
                content: "Testo modificato".into()
            }]
        );
        assert!(history.delete_text_expansion(id).unwrap());
        assert!(history.text_expansions().unwrap().is_empty());
    }

    #[test]
    fn buddybar_scripts_seed_once_encrypt_source_and_preserve_local_changes() {
        let db = TempDb::new();
        let history = open(&db.0);
        let sample = history.buddybar_scripts().unwrap().remove(0);
        assert_eq!(sample.name, "sample");
        assert_eq!(sample.source, SAMPLE_SCRIPT);
        assert_eq!(sample.language, ScriptLanguage::JavaScript);
        assert!(sample.approved);
        assert!(!sample.api_approved);
        let sealed: Vec<u8> = history
            .connection
            .query_row(
                "SELECT source_cipher FROM buddybar_scripts WHERE id = ?1",
                [sample.id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(
            !sealed
                .windows(b"export".len())
                .any(|bytes| bytes == b"export")
        );
        let other = history
            .save_buddybar_script(None, "demo", "desc", "export function main() { return 0; }")
            .unwrap()
            .unwrap();
        assert_eq!(
            history
                .save_buddybar_script(Some(-1), "missing", "", SAMPLE_SCRIPT)
                .unwrap(),
            None
        );
        assert!(
            history
                .save_buddybar_script(None, "DEMO", "", SAMPLE_SCRIPT)
                .is_err()
        );
        assert_eq!(history.buddybar_scripts().unwrap().len(), 2);
        history
            .save_buddybar_script(Some(other), "renamed", "updated", SAMPLE_SCRIPT)
            .unwrap();
        assert!(
            history
                .save_buddybar_script(Some(other), "SAMPLE", "", SAMPLE_SCRIPT)
                .is_err()
        );
        assert_eq!(history.buddybar_scripts().unwrap()[0].name, "renamed");
        assert!(history.delete_buddybar_script(sample.id).unwrap());
        drop(history);

        let history = open(&db.0);
        let scripts = history.buddybar_scripts().unwrap();
        assert_eq!(scripts.len(), 1);
        assert_eq!(scripts[0].name, "renamed");
        assert_eq!(scripts[0].source, SAMPLE_SCRIPT);
        assert!(!history.delete_buddybar_script(sample.id).unwrap());
    }

    #[test]
    fn script_consent_is_revoked_only_when_code_or_language_changes() {
        let db = TempDb::new();
        let history = open(&db.0);
        let id = history
            .save_typed_script(
                None,
                "demo",
                "",
                "Write-Output 'ok'",
                ScriptLanguage::PowerShell,
                None,
            )
            .unwrap()
            .unwrap();
        let script = history
            .buddybar_scripts()
            .unwrap()
            .into_iter()
            .find(|script| script.id == id)
            .unwrap();
        assert!(!script.approved);
        assert!(!script.api_approved);
        history.approve_script(id, &["C:\\Demo".into()]).unwrap();
        history
            .save_typed_script(
                Some(id),
                "renamed",
                "new",
                "Write-Output 'ok'",
                ScriptLanguage::PowerShell,
                None,
            )
            .unwrap();
        let script = history
            .buddybar_scripts()
            .unwrap()
            .into_iter()
            .find(|script| script.id == id)
            .unwrap();
        assert!(script.approved);
        assert!(script.api_approved);
        assert_eq!(script.folders, ["C:\\Demo"]);
        assert!(history.revoke_script_apis(id).unwrap());
        let revoked = history
            .buddybar_scripts()
            .unwrap()
            .into_iter()
            .find(|script| script.id == id)
            .unwrap();
        assert!(!revoked.approved && !revoked.api_approved && revoked.folders.is_empty());
        history.approve_script(id, &["C:\\Demo".into()]).unwrap();
        history
            .save_typed_script(
                Some(id),
                "renamed",
                "new",
                "Write-Output 'changed'",
                ScriptLanguage::PowerShell,
                None,
            )
            .unwrap();
        drop(history);
        let history = open(&db.0);
        let script = history
            .buddybar_scripts()
            .unwrap()
            .into_iter()
            .find(|script| script.id == id)
            .unwrap();
        assert!(!script.approved);
        assert!(!script.api_approved);
        assert!(script.folders.is_empty());
        history.approve_script(id, &["C:\\Demo".into()]).unwrap();
        history
            .save_typed_script(
                Some(id),
                "renamed",
                "new",
                "Write-Output 'changed'",
                ScriptLanguage::JavaScript,
                None,
            )
            .unwrap();
        let script = history
            .buddybar_scripts()
            .unwrap()
            .into_iter()
            .find(|script| script.id == id)
            .unwrap();
        assert_eq!(script.language, ScriptLanguage::JavaScript);
        assert!(!script.approved);
        assert!(!script.api_approved);
        assert!(script.folders.is_empty());
    }

    #[test]
    fn script_aliases_are_unique_survive_alias_edits_and_clear_on_delete() {
        let db = TempDb::new();
        let history = open(&db.0);
        let id = history
            .save_typed_script(
                None,
                "bw",
                "Vault",
                "Write-Output 'ok'",
                ScriptLanguage::PowerShell,
                Some(".bw"),
            )
            .unwrap()
            .unwrap();
        assert_eq!(
            history.buddybar_script_aliases().unwrap(),
            vec![(id, ".bw".to_owned())]
        );
        history.approve_script(id, &[]).unwrap();
        history
            .save_typed_script(
                Some(id),
                "bw",
                "Vault updated",
                "Write-Output 'ok'",
                ScriptLanguage::PowerShell,
                Some(".BW"),
            )
            .unwrap();
        let script = history
            .buddybar_scripts()
            .unwrap()
            .into_iter()
            .find(|script| script.id == id)
            .unwrap();
        assert_eq!(script.alias.as_deref(), Some(".BW"));
        assert!(script.approved);
        assert!(history.set_script_alias(id, Some(".vault")).unwrap());
        assert!(history.set_script_alias(id, Some(".BW")).unwrap());
        assert!(
            history
                .save_typed_script(
                    None,
                    "other",
                    "",
                    "export function main() { return 0; }",
                    ScriptLanguage::JavaScript,
                    Some(".bw"),
                )
                .is_err()
        );
        let other = history
            .save_typed_script(
                None,
                "other",
                "",
                "export function main() { return 0; }",
                ScriptLanguage::JavaScript,
                None,
            )
            .unwrap()
            .unwrap();
        assert_ne!(other, id);
        assert!(history.set_script_alias(id, None).unwrap());
        let script = history
            .buddybar_scripts()
            .unwrap()
            .into_iter()
            .find(|script| script.id == id)
            .unwrap();
        assert_eq!(script.alias, None);
        assert!(script.approved);
        assert!(history.delete_buddybar_script(id).unwrap());
        assert!(history.buddybar_script_aliases().unwrap().is_empty());
    }

    #[test]
    fn schema_v14_migration_adds_script_aliases_without_touching_scripts() {
        let db = TempDb::new();
        let history = open(&db.0);
        let id = history
            .save_typed_script(
                None,
                "bw",
                "Vault",
                "Write-Output 'ok'",
                ScriptLanguage::PowerShell,
                Some(".bw"),
            )
            .unwrap()
            .unwrap();
        history
            .connection
            .execute_batch(
                "DROP INDEX buddybar_scripts_alias;
                 ALTER TABLE buddybar_scripts DROP COLUMN alias;
                 PRAGMA user_version = 14;",
            )
            .unwrap();
        drop(history);
        let history = open(&db.0);
        let script = history
            .buddybar_scripts()
            .unwrap()
            .into_iter()
            .find(|script| script.id == id)
            .unwrap();
        assert_eq!(script.name, "bw");
        assert_eq!(script.alias, None);
        assert!(history.buddybar_script_aliases().unwrap().is_empty());
    }

    #[test]
    fn existing_javascript_scripts_remain_approved_after_migration() {
        let db = TempDb::new();
        let history = open(&db.0);
        history
            .save_buddybar_script(None, "local", "kept", SAMPLE_SCRIPT)
            .unwrap();
        history
            .connection
            .execute_batch(
                "DROP INDEX buddybar_scripts_alias;
             ALTER TABLE buddybar_scripts DROP COLUMN alias;
             ALTER TABLE buddybar_scripts DROP COLUMN folders;
             ALTER TABLE buddybar_scripts DROP COLUMN api_approved;
             ALTER TABLE buddybar_scripts DROP COLUMN approved;
             ALTER TABLE buddybar_scripts DROP COLUMN language;
             PRAGMA user_version = 13;",
            )
            .unwrap();
        drop(history);
        let history = open(&db.0);
        let scripts = history.buddybar_scripts().unwrap();
        assert_eq!(scripts.len(), 2);
        assert!(
            scripts
                .iter()
                .all(|script| script.language == ScriptLanguage::JavaScript
                    && script.approved
                    && !script.api_approved
                    && script.folders.is_empty())
        );
        assert_eq!(
            scripts
                .iter()
                .find(|script| script.name == "local")
                .unwrap()
                .description,
            "kept"
        );
    }

    #[test]
    fn buddybar_script_tampering_is_reported_without_replacing_source() {
        let db = TempDb::new();
        let history = open(&db.0);
        history
            .connection
            .execute(
                "UPDATE buddybar_scripts SET source_cipher = X'00' WHERE name = 'sample'",
                [],
            )
            .unwrap();
        assert!(history.buddybar_scripts().is_err());
    }

    fn insert_clipboard_at(history: &History, text: &str, captured_at: i64, pinned: bool) -> i64 {
        let sealed = history.cipher.seal(text, crypto::CLIPBOARD_TEXT).unwrap();
        history
            .connection
            .execute(
                "INSERT INTO clipboard_history
                 (payload_kind, payload_cipher, byte_len, captured_at, is_pinned, content_kind)
                 VALUES ('text', ?1, ?2, ?3, ?4, ?5)",
                params![
                    sealed,
                    text.len() as i64,
                    captured_at,
                    pinned,
                    detect_kind(text).storage_key()
                ],
            )
            .unwrap();
        history.connection.last_insert_rowid()
    }

    #[test]
    fn entries_persist_and_search_is_unicode_case_insensitive() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        assert!(history.save_text("Über Café").unwrap());
        drop(history);

        let history = open(&db.0);
        let results = history
            .entries()
            .unwrap()
            .into_iter()
            .filter(|entry| matches_query(&entry.text, "ÜBER"))
            .collect::<Vec<_>>();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].text, "Über Café");
    }

    #[test]
    fn clipboard_entries_persist_detected_content_kind() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        history.save_text("plain text").unwrap();
        history.save_text("{\"capture\": true}").unwrap();
        history.save_text("fn main() {}").unwrap();

        let entries = history.entries().unwrap();
        assert_eq!(
            entries
                .iter()
                .map(|entry| (entry.text.as_str(), entry.kind))
                .collect::<Vec<_>>(),
            [
                ("fn main() {}", ContentKind::Code),
                ("{\"capture\": true}", ContentKind::Json),
                ("plain text", ContentKind::PlainText),
            ]
        );
        let json_id = entries
            .iter()
            .find(|entry| entry.text == "{\"capture\": true}")
            .unwrap()
            .id;
        let stored: String = history
            .connection
            .query_row(
                "SELECT content_kind FROM clipboard_history WHERE id = ?1",
                [json_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(stored, "json");
    }

    #[test]
    fn update_entry_text_preserves_identity_position_and_pin() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        history.save_text("first").unwrap();
        history.save_text("second").unwrap();
        let entries = history.entries().unwrap();
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.text.as_str())
                .collect::<Vec<_>>(),
            ["second", "first"]
        );
        let target = entries
            .iter()
            .find(|entry| entry.text == "first")
            .unwrap()
            .clone();
        let other_id = entries
            .iter()
            .find(|entry| entry.text == "second")
            .unwrap()
            .id;
        assert_eq!(history.toggle_pin(target.id).unwrap(), Some(true));

        let outcome = history
            .update_entry_text(target.id, "{\"edited\": true}")
            .unwrap();
        let UpdateEntryOutcome::Updated(updated) = outcome else {
            panic!("expected updated entry, got {outcome:?}");
        };
        assert_eq!(updated.id, target.id);
        assert_eq!(updated.text, "{\"edited\": true}");
        assert_eq!(updated.kind, ContentKind::Json);
        assert!(updated.pinned);
        assert_eq!(updated.captured_at, target.captured_at);

        drop(history);
        let history = open(&db.0);
        let entries = history.entries().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            [target.id, other_id]
        );
        let edited = entries.iter().find(|entry| entry.id == target.id).unwrap();
        assert_eq!(edited.text, "{\"edited\": true}");
        assert_eq!(edited.kind, ContentKind::Json);
        assert!(edited.pinned);
        assert_eq!(edited.captured_at, target.captured_at);
    }

    #[test]
    fn update_entry_text_rejects_invalid_duplicate_and_oversized_edits() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        history.save_text("other").unwrap();
        history.save_text("target").unwrap();
        let target = history
            .entries()
            .unwrap()
            .into_iter()
            .find(|entry| entry.text == "target")
            .unwrap();

        assert_eq!(
            history.update_entry_text(target.id, "").unwrap(),
            UpdateEntryOutcome::Invalid
        );
        assert_eq!(
            history
                .update_entry_text(target.id, &"x".repeat(MAX_ENTRY_BYTES + 1))
                .unwrap(),
            UpdateEntryOutcome::TooLarge
        );
        assert_eq!(
            history.update_entry_text(target.id, "other\n").unwrap(),
            UpdateEntryOutcome::Duplicate
        );
        assert_eq!(
            history.update_entry_text(9999, "changed").unwrap(),
            UpdateEntryOutcome::NotFound
        );
        let unchanged = history
            .entries()
            .unwrap()
            .into_iter()
            .find(|entry| entry.id == target.id)
            .unwrap();
        assert_eq!(unchanged.text, "target");
        assert_eq!(unchanged.kind, ContentKind::PlainText);

        assert!(matches!(
            history.update_entry_text(target.id, "target \n").unwrap(),
            UpdateEntryOutcome::Updated(entry) if entry.id == target.id && entry.text == "target \n"
        ));
    }

    #[test]
    fn update_entry_text_rejects_edits_over_the_history_byte_limit() {
        let db = TempDb::new();
        let history = open(&db.0);
        for index in 0..10 {
            let prefix = format!("{index}:");
            let text = format!("{prefix}{}", "x".repeat(MAX_ENTRY_BYTES - prefix.len()));
            insert_clipboard_at(&history, &text, 2_000_000_000, true);
        }
        let target_id = insert_clipboard_at(&history, "small", 2_000_000_000, true);
        let mut history = history;

        assert_eq!(
            history
                .update_entry_text(target_id, "slightly larger")
                .unwrap(),
            UpdateEntryOutcome::HistoryFull
        );
        let entry = history
            .entries()
            .unwrap()
            .into_iter()
            .find(|entry| entry.id == target_id)
            .unwrap();
        assert_eq!(entry.text, "small");
    }

    #[test]
    fn failed_history_update_leaves_the_stored_entry_intact() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        history.save_text("original").unwrap();
        let target = history.entries().unwrap().remove(0);
        history
            .connection
            .execute_batch(
                "CREATE TRIGGER reject_history_update BEFORE UPDATE ON clipboard_history
                 BEGIN SELECT RAISE(ABORT, 'test failure'); END;",
            )
            .unwrap();

        assert!(history.update_entry_text(target.id, "changed").is_err());
        let entry = history.entries().unwrap().remove(0);
        assert_eq!(entry.text, "original");
        assert_eq!(entry.kind, target.kind);
    }

    #[test]
    fn duplicate_moves_to_top_without_creating_another_entry() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        history.save_text("first").unwrap();
        history.save_text("second").unwrap();
        history.save_text("first").unwrap();

        let entries = history.entries().unwrap();
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.text.as_str())
                .collect::<Vec<_>>(),
            ["first", "second"]
        );
        assert_eq!(entries.len(), 2);
    }

    #[test]
    fn visually_duplicate_capture_keeps_latest_text_at_top_and_preserves_pin() {
        const NOW: i64 = 2_000_000_000;
        let db = TempDb::new();
        let mut history = open(&db.0);
        history.save_text_at("repeat", NOW).unwrap();
        let id = history.entries_at(NOW).unwrap()[0].id;
        assert_eq!(history.toggle_pin_at(id, NOW).unwrap(), Some(true));
        history.save_text_at("other", NOW + 1).unwrap();
        history.save_text_at("repeat\r\n", NOW + 2).unwrap();

        let entries = history.entries_at(NOW + 3).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].text, "repeat\r\n");
        assert!(entries[0].pinned);
        assert_eq!(entries[1].text, "other");

        history.save_text_at("repeat", NOW + 4).unwrap();
        let entries = history.entries_at(NOW + 5).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].text, "repeat");
        assert!(entries[0].pinned);
    }

    #[test]
    fn opening_history_merges_existing_visual_duplicates_keeping_latest_and_pin() {
        let db = TempDb::new();
        let now = unix_time_seconds().unwrap();
        let history = open(&db.0);
        insert_clipboard_at(&history, "merge\r\n", now, true);
        insert_clipboard_at(&history, "merge", now, false);
        insert_clipboard_at(&history, "other ", now, false);
        insert_clipboard_at(&history, "other", now, false);
        drop(history);

        let history = open(&db.0);
        let entries = history.entries().unwrap();
        assert_eq!(
            entries
                .iter()
                .map(|entry| (entry.text.as_str(), entry.pinned))
                .collect::<Vec<_>>(),
            [("merge", true), ("other", false)]
        );
    }

    #[test]
    fn pinning_persists_orders_first_and_protects_expiration_until_unpinned() {
        let db = TempDb::new();
        let now = unix_time_seconds().unwrap();
        let mut history = open(&db.0);
        history.save_text_at("first", now).unwrap();
        let first = history.entries_at(now).unwrap()[0].clone();
        history.save_text_at("second", now + 1).unwrap();

        assert_eq!(
            history.toggle_pin_at(first.id, now + 1).unwrap(),
            Some(true)
        );
        assert_eq!(
            history
                .entries_at(now + HISTORY_RETENTION_SECONDS + 1)
                .unwrap()
                .iter()
                .map(|entry| entry.text.as_str())
                .collect::<Vec<_>>(),
            ["first"]
        );
        drop(history);

        let history = open(&db.0);
        let pinned = history
            .entries_at(now + HISTORY_RETENTION_SECONDS + 1)
            .unwrap();
        assert_eq!(pinned[0].text, "first");
        assert!(pinned[0].pinned);
        assert_eq!(
            history
                .toggle_pin_at(first.id, now + HISTORY_RETENTION_SECONDS + 1)
                .unwrap(),
            Some(false)
        );
        assert!(
            history
                .entries_at(now + HISTORY_RETENTION_SECONDS + 1)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn recopying_a_pinned_duplicate_keeps_pin_and_renews_retention() {
        const COPIED_AT: i64 = 2_000_000_000;
        let db = TempDb::new();
        let mut history = open(&db.0);
        history.save_text_at("repeat", COPIED_AT).unwrap();
        let id = history.entries_at(COPIED_AT).unwrap()[0].id;
        assert_eq!(history.toggle_pin_at(id, COPIED_AT).unwrap(), Some(true));
        history.save_text_at("repeat", COPIED_AT + 1).unwrap();

        let entry = history
            .entries_at(COPIED_AT + HISTORY_RETENTION_SECONDS + 1)
            .unwrap()
            .pop()
            .unwrap();
        assert_eq!(entry.text, "repeat");
        assert!(entry.pinned);
        let captured_at: i64 = history
            .connection
            .query_row(
                "SELECT captured_at FROM clipboard_history WHERE id = ?1",
                [entry.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(captured_at, COPIED_AT + 1);
    }

    #[test]
    fn expired_unpinned_entries_cannot_be_pinned_from_a_stale_history_view() {
        const NOW: i64 = 2_000_000_000;
        let db = TempDb::new();
        let history = open(&db.0);
        let id = insert_clipboard_at(
            &history,
            "expired",
            NOW - HISTORY_RETENTION_SECONDS - 1,
            false,
        );

        assert_eq!(history.toggle_pin_at(id, NOW).unwrap(), None);
        assert!(history.entries_at(NOW).unwrap().is_empty());
    }

    #[test]
    fn pinned_entries_are_never_evicted_and_new_captures_respect_both_caps() {
        const NOW: i64 = 2_000_000_000;
        let count_db = TempDb::new();
        let count_history = open(&count_db.0);
        for index in 0..MAX_ENTRIES {
            insert_clipboard_at(&count_history, &format!("pinned-{index}"), NOW, true);
        }
        let mut count_history = count_history;
        assert!(!count_history.save_text_at("new", NOW + 1).unwrap());
        let entries = count_history.entries_at(NOW + 1).unwrap();
        assert_eq!(entries.len(), MAX_ENTRIES);
        assert!(entries.iter().all(|entry| entry.pinned));
        assert!(!entries.iter().any(|entry| entry.text == "new"));

        let byte_db = TempDb::new();
        let byte_history = open(&byte_db.0);
        for index in 0..10 {
            let prefix = format!("{index}:");
            let text = format!("{prefix}{}", "x".repeat(MAX_ENTRY_BYTES - prefix.len()));
            insert_clipboard_at(&byte_history, &text, NOW, true);
        }
        let mut byte_history = byte_history;
        assert!(!byte_history.save_text_at("new", NOW + 1).unwrap());
        let entries = byte_history.entries_at(NOW + 1).unwrap();
        assert_eq!(entries.len(), 10);
        assert!(entries.iter().all(|entry| entry.pinned));
        assert!(!entries.iter().any(|entry| entry.text == "new"));
        let total_bytes: usize = entries.iter().map(|entry| entry.text.len()).sum();
        assert_eq!(total_bytes, MAX_HISTORY_BYTES);
    }

    #[test]
    fn expiration_removes_entries_at_boundary_and_blocks_restore() {
        const NOW: i64 = 2_000_000_000;
        let db = TempDb::new();
        let history = open(&db.0);
        let cutoff = expiration_cutoff(NOW, HISTORY_RETENTION_SECONDS);
        let insert =
            |text: &str, captured_at: i64| insert_clipboard_at(&history, text, captured_at, false);
        insert("old", cutoff - 1);
        let boundary_id = insert("boundary", cutoff);
        insert("fresh", cutoff + 1);
        insert("future", NOW + 1);

        let entries = history.entries_at(NOW).unwrap();
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.text.as_str())
                .collect::<Vec<_>>(),
            ["future", "fresh"]
        );
        assert!(history.get_at(boundary_id, NOW).unwrap().is_none());
    }

    #[test]
    fn recopying_a_duplicate_refreshes_its_expiration_time() {
        const COPIED_AT: i64 = 2_000_000_000;
        let db = TempDb::new();
        let mut history = open(&db.0);
        history.save_text_at("repeat", COPIED_AT).unwrap();
        history.save_text_at("repeat", COPIED_AT + 1).unwrap();

        assert_eq!(
            history
                .entries_at(COPIED_AT + HISTORY_RETENTION_SECONDS)
                .unwrap()
                .len(),
            1
        );
        assert!(
            history
                .entries_at(COPIED_AT + 1 + HISTORY_RETENTION_SECONDS)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn opening_history_prunes_expired_rows_when_capture_is_disabled() {
        let db = TempDb::new();
        let history = open(&db.0);
        let now = unix_time_seconds().unwrap();
        insert_clipboard_at(
            &history,
            "expired",
            expiration_cutoff(now, HISTORY_RETENTION_SECONDS) - 1,
            false,
        );
        drop(history);

        let history = open(&db.0);
        assert!(!history.capture_enabled().unwrap());
        assert!(history.entries().unwrap().is_empty());
    }

    #[test]
    fn removes_only_the_requested_entry_and_ignores_unknown_ids() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        history.save_text("first").unwrap();
        history.save_text("second").unwrap();
        let first = history
            .entries()
            .unwrap()
            .into_iter()
            .find(|entry| entry.text == "first")
            .unwrap();

        assert_eq!(history.toggle_pin(first.id).unwrap(), Some(true));
        assert!(history.remove(first.id).unwrap());
        assert!(!history.remove(first.id).unwrap());
        assert_eq!(history.entries().unwrap().len(), 1);
        assert_eq!(history.entries().unwrap()[0].text, "second");
    }

    #[test]
    fn capture_preference_defaults_off_and_persists() {
        let db = TempDb::new();
        {
            let history = open(&db.0);
            assert!(!history.capture_enabled().unwrap());
            history.set_capture_enabled(true).unwrap();
        }
        assert!(open(&db.0).capture_enabled().unwrap());
    }

    #[test]
    fn enforces_entry_count_and_total_byte_limits() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        history.save_text("pinned-entry").unwrap();
        let pinned_id = history.entries().unwrap()[0].id;
        assert_eq!(history.toggle_pin(pinned_id).unwrap(), Some(true));
        for index in 0..=MAX_ENTRIES {
            history.save_text(&format!("entry-{index}")).unwrap();
        }
        let entries = history.entries().unwrap();
        assert_eq!(entries.len(), MAX_ENTRIES);
        assert!(
            entries
                .iter()
                .any(|entry| entry.id == pinned_id && entry.pinned)
        );
        assert!(entries.iter().any(|entry| entry.text == "entry-500"));

        let large_db = TempDb::new();
        let mut large_history = open(&large_db.0);
        let first_prefix = "0:";
        let first_text = format!(
            "{first_prefix}{}",
            "x".repeat(MAX_ENTRY_BYTES - first_prefix.len())
        );
        assert!(large_history.save_text(&first_text).unwrap());
        let first_id = large_history.entries().unwrap()[0].id;
        assert_eq!(large_history.toggle_pin(first_id).unwrap(), Some(true));
        for index in 1..11 {
            let prefix = format!("{index}:");
            let text = format!("{prefix}{}", "x".repeat(MAX_ENTRY_BYTES - prefix.len()));
            assert!(large_history.save_text(&text).unwrap());
        }
        let entries = large_history.entries().unwrap();
        assert_eq!(entries.len(), 10);
        let bytes: usize = entries.iter().map(|entry| entry.text.len()).sum();
        assert!(bytes <= MAX_HISTORY_BYTES);
        assert!(
            entries
                .iter()
                .any(|entry| entry.id == first_id && entry.pinned)
        );
        assert!(!entries.iter().any(|entry| entry.text.starts_with("1:")));
        assert!(entries.iter().any(|entry| entry.text.starts_with("10:")));
        assert!(
            !large_history
                .save_text(&"x".repeat(MAX_ENTRY_BYTES + 1))
                .unwrap()
        );
    }

    #[test]
    fn failed_duplicate_replacement_rolls_back_the_deleted_entry() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        history.save_text("keep me").unwrap();
        let id = history.entries().unwrap()[0].id;
        assert_eq!(history.toggle_pin(id).unwrap(), Some(true));
        history
            .connection
            .execute_batch(
                "CREATE TRIGGER reject_insert BEFORE INSERT ON clipboard_history
                 BEGIN SELECT RAISE(ABORT, 'test failure'); END;",
            )
            .unwrap();

        assert!(history.save_text("keep me").is_err());
        let entry = history.entries().unwrap().remove(0);
        assert_eq!(entry.text, "keep me");
        assert!(entry.pinned);
    }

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
    fn default_catalog_is_seeded_on_first_open_and_not_reset_on_reopen() {
        let db = TempDb::new();
        let history = open(&db.0);
        let has_vscode: bool = history
            .connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM applications WHERE app_name = 'code.exe')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let shortcut_count: i64 = history
            .connection
            .query_row(
                "SELECT COUNT(*) FROM shortcuts s
                 JOIN applications a ON a.id = s.app_id
                 WHERE a.app_name = 'code.exe'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let application_count: i64 = history
            .connection
            .query_row("SELECT COUNT(*) FROM applications", [], |row| row.get(0))
            .unwrap();
        let total_shortcut_count: i64 = history
            .connection
            .query_row("SELECT COUNT(*) FROM shortcuts", [], |row| row.get(0))
            .unwrap();
        assert!(has_vscode);
        assert!(shortcut_count > 0);
        assert_eq!(application_count, 17);
        assert_eq!(total_shortcut_count, 526);

        history
            .connection
            .execute(
                "UPDATE applications SET display_name = 'My VS Code' WHERE app_name = 'code.exe'",
                [],
            )
            .unwrap();
        drop(history);

        let reopened = open(&db.0);
        assert_eq!(
            reopened
                .connection
                .query_row(
                    "SELECT display_name FROM applications WHERE app_name = 'code.exe'",
                    [],
                    |row| row.get::<_, String>(0),
                )
                .unwrap(),
            "My VS Code"
        );
    }

    #[test]
    fn catalog_lookup_is_case_insensitive_and_returns_seeded_chrome_shortcuts() {
        let db = TempDb::new();
        let history = open(&db.0);
        let profile = history.catalog_profile("CHROME.EXE").unwrap().unwrap();

        assert_eq!(profile.name, "Google Chrome");
        assert!(profile.shortcuts.iter().any(|shortcut| {
            shortcut.description == "Open a new tab and switch to it"
                && shortcut.keys_storage == r#"["Ctrl","T"]"#
        }));
        let last = profile.shortcuts.last().unwrap().id;
        assert!(history.record_catalog_usage(profile.id, last).unwrap());
        let ranked = history.catalog_profile("chrome.exe").unwrap().unwrap();
        assert_eq!(ranked.shortcuts[0].id, last);
        assert!(history.catalog_profile("missing.exe").unwrap().is_none());
    }

    #[test]
    fn toggling_catalog_favorite_persists_and_preserves_shortcut_data() {
        let db = TempDb::new();
        let history = open(&db.0);
        let profile = history.catalog_profile("chrome.exe").unwrap().unwrap();
        let shortcut_id = profile.shortcuts[0].id;
        history
            .connection
            .execute(
                "UPDATE shortcuts SET usage_count = 9 WHERE id = ?1",
                [shortcut_id],
            )
            .unwrap();

        assert_eq!(
            history
                .toggle_catalog_favorite(profile.id, shortcut_id)
                .unwrap(),
            Some(true)
        );
        assert_eq!(
            history
                .toggle_catalog_favorite(profile.id, shortcut_id)
                .unwrap(),
            Some(false)
        );
        assert_eq!(
            history
                .toggle_catalog_favorite(profile.id, shortcut_id)
                .unwrap(),
            Some(true)
        );
        assert_eq!(
            history
                .toggle_catalog_favorite(profile.id + 100, shortcut_id)
                .unwrap(),
            None
        );
        drop(history);

        let reopened = open(&db.0);
        let stored: (i64, i64) = reopened
            .connection
            .query_row(
                "SELECT starred, usage_count FROM shortcuts WHERE id = ?1",
                [shortcut_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(stored, (1, 9));
        assert_eq!(
            reopened
                .catalog_profile("chrome.exe")
                .unwrap()
                .unwrap()
                .shortcuts[0]
                .id,
            shortcut_id
        );
    }

    #[test]
    fn restoring_catalog_defaults_changes_only_keys_and_is_idempotent() {
        let db = TempDb::new();
        let history = open(&db.0);
        let profile = history.catalog_profile("chrome.exe").unwrap().unwrap();
        let shortcut_id = profile.shortcuts[0].id;
        history
            .connection
            .execute(
                "UPDATE shortcuts SET keys_storage = '[\"Alt\",\"Q\"]',
                     starred = 1, usage_count = 7 WHERE id = ?1",
                [shortcut_id],
            )
            .unwrap();

        assert_eq!(
            history
                .restore_catalog_default_keys(profile.id, shortcut_id)
                .unwrap(),
            Some(true)
        );
        assert_eq!(
            history
                .restore_catalog_default_keys(profile.id, shortcut_id)
                .unwrap(),
            Some(false)
        );
        assert_eq!(
            history
                .restore_catalog_default_keys(profile.id + 100, shortcut_id)
                .unwrap(),
            None
        );
        let stored: (String, String, i64, i64) = history
            .connection
            .query_row(
                "SELECT keys_storage, default_keys, starred, usage_count
                 FROM shortcuts WHERE id = ?1",
                [shortcut_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(stored.0, stored.1);
        assert_eq!((stored.2, stored.3), (1, 7));
    }

    #[test]
    fn catalog_editor_changes_defaults_and_custom_profiles_persist_without_resetting_seed() {
        let db = TempDb::new();
        let history = open(&db.0);
        let chrome = history.catalog_profile("chrome.exe").unwrap().unwrap();
        let shortcut = &chrome.shortcuts[0];
        assert!(!chrome.user_defined);
        assert!(!shortcut.user_defined);
        assert!(!history.remove_catalog_profile(chrome.id).unwrap());
        assert!(
            !history
                .remove_catalog_shortcut(chrome.id, shortcut.id)
                .unwrap()
        );

        assert!(
            history
                .update_catalog_profile(chrome.id, "my-chrome.exe", "My Chrome")
                .unwrap()
        );
        assert!(
            history
                .update_catalog_shortcut(
                    chrome.id,
                    shortcut.id,
                    r#"["Ctrl","Shift","T"]"#,
                    "Open a private tab",
                )
                .unwrap()
        );
        assert!(
            history
                .create_catalog_profile("custom.exe", "Custom app")
                .is_ok()
        );
        assert!(
            history
                .create_catalog_profile("FIREFOX.EXE", "Duplicate")
                .is_err()
        );
        drop(history);

        let reopened = open(&db.0);
        let updated = reopened.catalog_profile("my-chrome.exe").unwrap().unwrap();
        assert_eq!(updated.name, "My Chrome");
        assert_eq!(updated.shortcuts[0].keys_storage, r#"["Ctrl","Shift","T"]"#);
        assert_eq!(updated.shortcuts[0].description, "Open a private tab");
        assert_eq!(reopened.catalog_profiles().unwrap().len(), 18);
    }

    #[test]
    fn catalog_editor_creates_edits_and_removes_custom_shortcuts_and_profiles() {
        let db = TempDb::new();
        let history = open(&db.0);
        let profile_id = history
            .create_catalog_profile("custom.exe", "Custom app")
            .unwrap();
        let shortcut_id = history
            .create_catalog_shortcut(profile_id, r#"["Ctrl","K"]"#, "Do a thing")
            .unwrap();
        let profile = history.catalog_profile("custom.exe").unwrap().unwrap();
        assert!(profile.user_defined);
        assert!(profile.shortcuts[0].user_defined);
        assert_eq!(profile.shortcuts[0].id, shortcut_id);

        assert!(
            history
                .update_catalog_shortcut(
                    profile_id,
                    shortcut_id,
                    r#"["Alt","F4"]"#,
                    "Close this app",
                )
                .unwrap()
        );
        assert_eq!(
            history
                .catalog_profile("custom.exe")
                .unwrap()
                .unwrap()
                .shortcuts[0]
                .description,
            "Close this app"
        );
        assert!(
            history
                .remove_catalog_shortcut(profile_id, shortcut_id)
                .unwrap()
        );
        assert!(history.remove_catalog_profile(profile_id).unwrap());
        assert!(history.catalog_profile("custom.exe").unwrap().is_none());
    }

    #[test]
    fn app_icons_store_auto_uploaded_override_reset_and_cascade() {
        let db = TempDb::new();
        let history = open(&db.0);
        let profile_id = history
            .create_catalog_profile("icon-test.exe", "Icon test")
            .unwrap();
        assert!(history.effective_icon(profile_id).unwrap().is_none());
        assert!(
            history
                .catalog_profile("icon-test.exe")
                .unwrap()
                .unwrap()
                .icon_revision
                .is_none()
        );

        let auto = b"auto-icon-png";
        let revision = history
            .store_auto_icon(profile_id, auto, "C:\\Apps\\app.exe|1|2")
            .unwrap()
            .unwrap();
        let icon = history.effective_icon(profile_id).unwrap().unwrap();
        assert_eq!(icon.source, IconSource::Extracted);
        assert_eq!(icon.png, auto);
        assert_eq!(
            history.auto_icon_source(profile_id).unwrap().as_deref(),
            Some("C:\\Apps\\app.exe|1|2")
        );
        assert_eq!(
            history
                .catalog_profile("icon-test.exe")
                .unwrap()
                .unwrap()
                .icon_revision,
            Some(revision)
        );

        let uploaded = b"uploaded-icon-png";
        let uploaded_revision = history
            .store_uploaded_icon(profile_id, uploaded)
            .unwrap()
            .unwrap();
        let icon = history.effective_icon(profile_id).unwrap().unwrap();
        assert_eq!(icon.source, IconSource::Uploaded);
        assert_eq!(icon.png, uploaded);
        assert_eq!(
            history
                .catalog_profile("icon-test.exe")
                .unwrap()
                .unwrap()
                .icon_revision,
            Some(uploaded_revision)
        );

        let refreshed_auto = b"refreshed-auto-png";
        let auto_revision = history
            .store_auto_icon(profile_id, refreshed_auto, "new-fingerprint")
            .unwrap()
            .unwrap();
        assert_eq!(auto_revision, uploaded_revision);
        assert_eq!(
            history.effective_icon(profile_id).unwrap().unwrap().png,
            uploaded
        );
        assert_eq!(
            history.auto_icon_png(profile_id).unwrap().as_deref(),
            Some(refreshed_auto.as_slice())
        );

        let reset = history.reset_uploaded_icon(profile_id).unwrap().unwrap();
        assert_eq!(reset.source, IconSource::Extracted);
        assert_eq!(reset.png, refreshed_auto);
        assert_eq!(
            history.effective_icon(profile_id).unwrap().unwrap().source,
            IconSource::Extracted
        );

        assert!(history.remove_catalog_profile(profile_id).unwrap());
        assert!(history.effective_icon(profile_id).unwrap().is_none());
        assert!(history.auto_icon_png(profile_id).unwrap().is_none());
    }

    #[test]
    fn insert_snippets_saves_all_items_and_tags_in_one_batch() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        let drafts = vec![
            crate::snippets::draft("Primo", "{\"a\": 1}", "#Lavoro, #JSON").unwrap(),
            crate::snippets::draft("Secondo", "testo", "").unwrap(),
        ];

        assert_eq!(history.insert_snippets(&drafts).unwrap(), 2);
        let snippets = history.snippets().unwrap();
        assert_eq!(snippets.len(), 2);
        assert!(
            snippets
                .iter()
                .all(|snippet| snippet.created_at > 0 && snippet.created_at == snippet.updated_at)
        );
        assert_eq!(
            snippets
                .iter()
                .find(|snippet| snippet.title == "Primo")
                .unwrap()
                .tags
                .iter()
                .map(|tag| tag.name.as_str())
                .collect::<Vec<_>>(),
            vec!["JSON", "Lavoro"]
        );
        let stored_title: Vec<u8> = history
            .connection
            .query_row(
                "SELECT title_cipher FROM snippets WHERE content_kind = 'json'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_ne!(stored_title, b"Primo");
    }

    #[test]
    fn snippets_create_edit_search_order_and_delete_with_tags() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        let first = crate::snippets::draft("First", "First content", "#Work, #Email").unwrap();
        let second = crate::snippets::draft("Second", "Second content", "#home").unwrap();
        let first_id = history
            .save_snippet_at(None, &first, 10)
            .unwrap()
            .unwrap()
            .id;
        let second_id = history
            .save_snippet_at(None, &second, 20)
            .unwrap()
            .unwrap()
            .id;
        let edited =
            crate::snippets::draft("Updated", "{\"changed\": true}", "#Work, #work").unwrap();
        history
            .save_snippet_at(Some(first_id), &edited, 30)
            .unwrap()
            .unwrap();

        let snippets = history.snippets().unwrap();
        assert_eq!(snippets[0].id, first_id);
        assert_eq!(snippets[0].title, "Updated");
        assert_eq!(snippets[0].kind, ContentKind::Json);
        assert_eq!(snippets[0].tags.len(), 1);
        assert_eq!(snippets[0].tags[0].normalized, "work");
        assert_eq!(snippets[0].created_at, 10);
        assert_eq!(snippets[0].updated_at, 30);
        assert_eq!(snippets[1].id, second_id);
        assert_eq!(snippets[1].kind, ContentKind::PlainText);

        let matches = snippets
            .iter()
            .filter(|snippet| {
                crate::snippets::matches_query(
                    &snippet.title,
                    &snippet.content,
                    &snippet.tags,
                    "HOME",
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].id, second_id);

        assert!(history.delete_snippet(first_id).unwrap());
        assert!(!history.delete_snippet(first_id).unwrap());
        assert_eq!(history.snippets().unwrap().len(), 1);
        let orphan_tags: i64 = history
            .connection
            .query_row(
                "SELECT COUNT(*) FROM snippet_tags WHERE snippet_id = ?1",
                [first_id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(orphan_tags, 0);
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
    fn failed_snippet_edit_keeps_the_existing_text_and_tags() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        let original = crate::snippets::draft("Original", "Keep this", "#safe").unwrap();
        let id = history
            .save_snippet_at(None, &original, 10)
            .unwrap()
            .unwrap()
            .id;
        history
            .connection
            .execute_batch(
                "CREATE TRIGGER reject_snippet_tag BEFORE INSERT ON snippet_tags
                 BEGIN SELECT RAISE(ABORT, 'test failure'); END;",
            )
            .unwrap();

        let changed = crate::snippets::draft("Changed", "{\"lost\": true}", "#new").unwrap();
        assert!(history.save_snippet_at(Some(id), &changed, 20).is_err());
        let snippet = history.snippets().unwrap().remove(0);
        assert_eq!(snippet.title, "Original");
        assert_eq!(snippet.content, "Keep this");
        assert_eq!(snippet.kind, ContentKind::PlainText);
        assert_eq!(snippet.tags[0].normalized, "safe");
    }

    #[test]
    fn create_snippet_inserts_without_replacing_existing_records() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        let first = crate::snippets::draft("First", "Keep first", "").unwrap();
        let second = crate::snippets::draft("Second", "Keep second", "").unwrap();

        let first_id = history.create_snippet(&first).unwrap().id;
        let second_id = history.create_snippet(&second).unwrap().id;

        assert_ne!(first_id, second_id);
        assert_eq!(history.snippets().unwrap().len(), 2);
        let updated = history.update_snippet(first_id, &second).unwrap();
        assert!(updated.is_some_and(|snippet| snippet.id == first_id && snippet.title == "Second"));
        let snippets = history.snippets().unwrap();
        assert_eq!(snippets.len(), 2);
        assert!(snippets.iter().any(|snippet| snippet.id == second_id));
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
    fn tampered_ciphertext_reports_an_error_instead_of_corrupt_text() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        history.save_text("authentic").unwrap();
        let mut sealed: Vec<u8> = history
            .connection
            .query_row("SELECT payload_cipher FROM clipboard_history", [], |row| {
                row.get(0)
            })
            .unwrap();
        *sealed.last_mut().unwrap() ^= 1;
        history
            .connection
            .execute("UPDATE clipboard_history SET payload_cipher = ?1", [sealed])
            .unwrap();

        assert!(history.entries().is_err());
        assert!(history.get(1).is_err());
    }

    #[test]
    fn cache_mirrors_database_after_captures_pins_snippets_and_pruning() {
        const NOW: i64 = 2_000_000_000;
        let cache_entries = |cache: &HistoryCache| {
            cache
                .filter_entries("")
                .into_iter()
                .filter_map(|index| cache.entry(index).cloned())
                .collect::<Vec<_>>()
        };
        let cache_snippets = |cache: &HistoryCache| {
            cache
                .filter_snippets("")
                .into_iter()
                .filter_map(|index| cache.snippet(index).cloned())
                .collect::<Vec<_>>()
        };
        let db = TempDb::new();
        let mut history = open(&db.0);
        insert_clipboard_at(
            &history,
            "expired",
            expiration_cutoff(NOW, HISTORY_RETENTION_SECONDS) - 1,
            false,
        );
        let mut cache = HistoryCache::new(history.entries().unwrap(), history.snippets().unwrap());

        let saved = history.capture_text_at("alpha", NOW).unwrap().unwrap();
        let alpha_id = saved.entry.id;
        cache.apply_capture(saved);
        assert_eq!(cache_entries(&cache), history.entries_at(NOW).unwrap());

        let outcome = history.toggle_pin_tracked_at(alpha_id, NOW + 1).unwrap();
        assert_eq!(outcome.pinned, Some(true));
        for id in outcome.removed_ids {
            cache.remove_entry(id);
        }
        cache.set_pinned(alpha_id, true);
        assert_eq!(cache_entries(&cache), history.entries_at(NOW + 1).unwrap());

        let saved = history
            .capture_text_at("alpha\r\n", NOW + 2)
            .unwrap()
            .unwrap();
        assert!(saved.entry.pinned);
        let saved_id = saved.entry.id;
        cache.apply_capture(saved);
        assert_eq!(cache_entries(&cache), history.entries_at(NOW + 2).unwrap());

        let saved = history.capture_text_at("beta", NOW + 3).unwrap().unwrap();
        let beta_id = saved.entry.id;
        cache.apply_capture(saved);
        assert!(history.remove(beta_id).unwrap());
        cache.remove_entry(beta_id);
        assert_eq!(cache_entries(&cache), history.entries_at(NOW + 3).unwrap());

        let first = crate::snippets::draft("First", "First content", "#Work").unwrap();
        let second = crate::snippets::draft("Second", "Second content", "#Home").unwrap();
        let created = history.save_snippet_at(None, &first, 10).unwrap().unwrap();
        let first_id = created.id;
        cache.upsert_snippet(created);
        let created = history.save_snippet_at(None, &second, 20).unwrap().unwrap();
        cache.upsert_snippet(created);
        let edited =
            crate::snippets::draft("Updated", "{\"changed\": true}", "#Work, #work").unwrap();
        let updated = history
            .save_snippet_at(Some(first_id), &edited, 30)
            .unwrap()
            .unwrap();
        cache.upsert_snippet(updated);
        assert_eq!(cache_snippets(&cache), history.snippets().unwrap());

        assert!(history.delete_snippet(first_id).unwrap());
        cache.remove_snippet(first_id);
        assert_eq!(cache_snippets(&cache), history.snippets().unwrap());
        assert_eq!(
            cache
                .filter_entries("alpha")
                .into_iter()
                .filter_map(|index| cache.entry(index).map(|entry| entry.id))
                .collect::<Vec<_>>(),
            [saved_id]
        );
    }

    #[test]
    fn writer_and_reader_share_wal_with_normal_synchronous() {
        let db = TempDb::new();
        let reader = open(&db.0);
        let writer = History::open_writer(&db.0, test_cipher()).unwrap();
        for history in [&reader, &writer] {
            let mode: String = history
                .connection
                .query_row("PRAGMA journal_mode", [], |row| row.get(0))
                .unwrap();
            assert_eq!(mode.to_lowercase(), "wal");
            let synchronous: i64 = history
                .connection
                .query_row("PRAGMA synchronous", [], |row| row.get(0))
                .unwrap();
            assert_eq!(synchronous, 1);
        }
        assert!(writer.toggle_pin(1).unwrap().is_none());
        assert!(reader.entries().unwrap().is_empty());
    }

    #[test]
    fn encrypted_database_rejects_a_different_key_without_losing_data() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        history.save_text("private").unwrap();
        drop(history);

        let wrong_key = Cipher::from_key(&[8; crypto::KEY_BYTES]);
        assert!(History::open(&db.0, wrong_key).is_err());
        let reopened = open(&db.0);
        assert_eq!(reopened.entries().unwrap()[0].text, "private");
    }

    #[test]
    fn configurable_retention_keeps_old_entries_until_the_configured_cutoff() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        let now = 2_000_000_000;
        history.set_rules(ClipboardRules {
            retention_seconds: 90 * 24 * 60 * 60,
            ..ClipboardRules::default()
        });
        insert_clipboard_at(&history, "sixty-days-old", now, false);
        assert_eq!(
            history.entries_at(now + 60 * 24 * 60 * 60).unwrap().len(),
            1
        );
        assert!(
            history
                .entries_at(now + 90 * 24 * 60 * 60)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn limit_impact_and_apply_evict_oldest_unpinned_and_persist_the_limit() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        let now = 2_000_000_000;
        let oldest_unpinned = insert_clipboard_at(&history, "old-unpinned", now, false);
        insert_clipboard_at(&history, "pinned", now, true);
        insert_clipboard_at(&history, "new-unpinned", now, false);

        let impact = history.limit_impact(LimitKind::MaxEntries, 2, now).unwrap();
        assert_eq!(impact.removed_count, 1);
        assert!(!impact.pinned_exceeded);
        assert_eq!(
            history.entries().unwrap().len(),
            3,
            "impact only inspects the database"
        );

        let applied = history
            .apply_clipboard_limit(LimitKind::MaxEntries, 2, "clipboard_max_entries", now)
            .unwrap();
        assert_eq!(applied, impact);
        let remaining = history.entries().unwrap();
        assert_eq!(remaining.len(), 2);
        assert!(remaining.iter().all(|entry| entry.id != oldest_unpinned));
        assert_eq!(
            history
                .preferences()
                .unwrap()
                .get("clipboard_max_entries")
                .map(String::as_str),
            Some("2")
        );

        let pinned_impact = history.limit_impact(LimitKind::MaxEntries, 0, now).unwrap();
        assert_eq!(pinned_impact.removed_count, 1);
        assert!(pinned_impact.pinned_exceeded);
        let pinned_applied = history
            .apply_clipboard_limit(LimitKind::MaxEntries, 0, "clipboard_max_entries", now)
            .unwrap();
        assert!(pinned_applied.pinned_exceeded);
        assert_eq!(history.entries().unwrap().len(), 1);
    }

    #[test]
    fn lowering_retention_prunes_only_old_unpinned_entries_and_updates_the_preference() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        let now = 2_000_000_000;
        let old = 10 * 24 * 60 * 60;
        insert_clipboard_at(&history, "old-unpinned", now - old, false);
        insert_clipboard_at(&history, "old-pinned", now - old, true);
        insert_clipboard_at(&history, "recent", now, false);

        let impact = history
            .limit_impact(LimitKind::RetentionDays, 5, now)
            .unwrap();
        assert_eq!(impact.removed_count, 1);
        assert!(!impact.pinned_exceeded);
        history
            .apply_clipboard_limit(LimitKind::RetentionDays, 5, "clipboard_retention_days", now)
            .unwrap();
        let texts = history
            .entries_at(now)
            .unwrap()
            .into_iter()
            .map(|entry| entry.text)
            .collect::<Vec<_>>();
        assert_eq!(texts, ["old-pinned", "recent"]);
        assert_eq!(
            history
                .preferences()
                .unwrap()
                .get("clipboard_retention_days")
                .map(String::as_str),
            Some("5")
        );
    }

    #[test]
    fn failed_limit_apply_rolls_back_deletions_and_preference() {
        let db = TempDb::new();
        let history = open(&db.0);
        let now = 2_000_000_000;
        insert_clipboard_at(&history, "first", now, false);
        insert_clipboard_at(&history, "second", now, false);
        history
            .connection
            .execute_batch(
                "CREATE TRIGGER reject_history_delete BEFORE DELETE ON clipboard_history
                 BEGIN SELECT RAISE(ABORT, 'test failure'); END;",
            )
            .unwrap();
        let mut history = history;
        assert!(
            history
                .apply_clipboard_limit(LimitKind::MaxEntries, 1, "clipboard_max_entries", now)
                .is_err()
        );
        assert_eq!(history.entries().unwrap().len(), 2);
        assert!(
            !history
                .preferences()
                .unwrap()
                .contains_key("clipboard_max_entries")
        );
    }

    #[test]
    fn read_handle_reads_images_from_a_second_connection() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        let png = header_png(64, 64, 48);
        let saved = history.capture_image_at(&png, 1_000).unwrap().unwrap();
        let reader = history.read_handle().unwrap();
        assert_eq!(
            reader.image_png(saved.entry.id).unwrap().as_deref(),
            Some(png.as_slice())
        );
    }

    fn header_png(width: u32, height: u32, len: usize) -> Vec<u8> {
        let mut png = vec![0u8; len.max(24)];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        png[8..12].copy_from_slice(&13u32.to_be_bytes());
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&width.to_be_bytes());
        png[20..24].copy_from_slice(&height.to_be_bytes());
        png
    }

    #[test]
    fn image_entries_persist_encrypted_png_and_metadata() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        assert!(history.save_text("text before").unwrap());
        let png = header_png(320, 200, 96);
        let saved = history.capture_image(&png).unwrap().unwrap();
        let info = saved.entry.image.unwrap();
        assert_eq!((info.width, info.height, info.byte_len), (320, 200, 96));
        assert_eq!(saved.entry.text, "");
        assert_eq!(saved.entry.kind, ContentKind::PlainText);

        let entries = history.entries().unwrap();
        assert_eq!(entries[0].id, saved.entry.id);
        assert_eq!(entries[0].image, Some(info));
        assert_eq!(entries[1].text, "text before");
        assert!(entries[1].image.is_none());
        assert_eq!(history.image_png(saved.entry.id).unwrap().unwrap(), png);
        assert_eq!(history.image_png(entries[1].id).unwrap(), None);
        let stored: Vec<u8> = history
            .connection
            .query_row(
                "SELECT payload_cipher FROM clipboard_history WHERE id = ?1",
                [saved.entry.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_ne!(stored, png);
        assert_eq!(
            history.get(entries[1].id).unwrap().unwrap().text,
            "text before"
        );

        drop(history);
        let history = open(&db.0);
        assert_eq!(history.image_png(saved.entry.id).unwrap().unwrap(), png);
        let entries = history.entries().unwrap();
        assert_eq!(entries[0].image, Some(info));
        assert_eq!(entries[1].text, "text before");
    }

    #[test]
    fn duplicate_images_dedupe_preserve_pin_and_reject_text_edits() {
        const NOW: i64 = 2_000_000_000;
        let db = TempDb::new();
        let mut history = open(&db.0);
        let first = header_png(64, 64, 48);
        let second = header_png(64, 64, 60);
        history.save_text_at("keep", NOW).unwrap();
        let saved = history.capture_image_at(&first, NOW + 1).unwrap().unwrap();
        let id = saved.entry.id;
        assert_eq!(history.toggle_pin_at(id, NOW + 2).unwrap(), Some(true));
        history.capture_image_at(&second, NOW + 3).unwrap().unwrap();
        let saved = history.capture_image_at(&first, NOW + 4).unwrap().unwrap();
        assert!(saved.entry.pinned);
        assert!(saved.removed_ids.contains(&id));

        let entries = history.entries_at(NOW + 5).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(
            entries.iter().filter(|entry| entry.image.is_some()).count(),
            2
        );
        assert_eq!(entries[0].id, saved.entry.id);
        assert!(entries[0].pinned);
        assert_eq!(
            history
                .update_entry_text(saved.entry.id, "replacement")
                .unwrap(),
            UpdateEntryOutcome::Invalid
        );
        assert_eq!(history.image_png(saved.entry.id).unwrap().unwrap(), first);
        // Same byte length as an image must not make a text capture collide with it.
        let same_len_text = "x".repeat(first.len());
        assert!(history.capture_text_at(&same_len_text, NOW + 5).is_ok());
    }

    #[test]
    fn image_capture_enforces_item_budget_pin_caps_and_limits() {
        const NOW: i64 = 2_000_000_000;
        let db = TempDb::new();
        let mut history = open(&db.0);
        history.set_rules(ClipboardRules {
            max_entries: 3,
            max_history_bytes: 500,
            retention_seconds: HISTORY_RETENTION_SECONDS,
        });
        assert!(
            history
                .capture_image_at(
                    &header_png(10, 10, crate::clipboard::MAX_IMAGE_BYTES + 1),
                    NOW
                )
                .unwrap()
                .is_none()
        );
        assert!(
            history
                .capture_image_at(b"not a png", NOW)
                .unwrap()
                .is_none()
        );

        let pinned = history
            .capture_image_at(&header_png(10, 10, 200), NOW + 1)
            .unwrap()
            .unwrap();
        assert_eq!(
            history.toggle_pin_at(pinned.entry.id, NOW + 2).unwrap(),
            Some(true)
        );
        assert!(
            history
                .capture_image_at(&header_png(11, 11, 150), NOW + 3)
                .unwrap()
                .is_some()
        );
        assert!(
            history
                .capture_image_at(&header_png(12, 12, 100), NOW + 4)
                .unwrap()
                .is_some()
        );
        let saved = history
            .capture_image_at(&header_png(13, 13, 100), NOW + 5)
            .unwrap()
            .unwrap();
        assert_eq!(saved.removed_ids.len(), 1);
        let entries = history.entries_at(NOW + 6).unwrap();
        assert_eq!(entries.len(), 3);
        assert!(
            entries
                .iter()
                .any(|entry| entry.id == pinned.entry.id && entry.pinned)
        );
        let total: i64 = history
            .connection
            .query_row("SELECT SUM(byte_len) FROM clipboard_history", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert!(total <= 500);

        // Pinned bytes count against the budget, so another capture that would exceed it is dropped.
        assert!(
            history
                .capture_image_at(&header_png(20, 20, 350), NOW + 7)
                .unwrap()
                .is_none()
        );
        assert_eq!(history.entries_at(NOW + 8).unwrap().len(), 3);
    }

    #[test]
    fn expired_images_are_pruned_and_blobs_are_no_longer_readable() {
        let db = TempDb::new();
        let mut history = open(&db.0);
        let saved = history
            .capture_image_at(&header_png(8, 8, 40), 0)
            .unwrap()
            .unwrap();
        assert!(history.entries().unwrap().is_empty());
        assert_eq!(history.image_png(saved.entry.id).unwrap(), None);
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
