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

mod clipboard;
mod migrations;
mod preferences;
use clipboard::*;
pub(crate) use migrations::unix_time_seconds;
use migrations::*;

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

#[cfg(test)]
mod tests {
    use std::{
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;

    pub(super) struct TempDb(pub(super) PathBuf);

    impl TempDb {
        pub(super) fn new() -> Self {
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

    pub(super) fn test_cipher() -> Cipher {
        Cipher::from_key(&TEST_KEY)
    }

    pub(super) fn open(path: &std::path::Path) -> History {
        History::open(path, test_cipher()).unwrap()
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

    pub(super) fn insert_clipboard_at(
        history: &History,
        text: &str,
        captured_at: i64,
        pinned: bool,
    ) -> i64 {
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

    pub(super) fn header_png(width: u32, height: u32, len: usize) -> Vec<u8> {
        let mut png = vec![0u8; len.max(24)];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        png[8..12].copy_from_slice(&13u32.to_be_bytes());
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&width.to_be_bytes());
        png[20..24].copy_from_slice(&height.to_be_bytes());
        png
    }
}
