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
use crate::full_backup::{ProfileRecord, ShortcutRecord};
use crate::snippets::{Draft, Tag};

mod catalog;
mod clipboard;
mod migrations;
mod preferences;
mod script_storage;
mod scripts;
mod snippets;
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
const SCRIPT_STORAGE_SCHEMA_VERSION: i64 = 16;
const SCHEMA_VERSION: i64 = SCRIPT_STORAGE_SCHEMA_VERSION;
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
            let _ = std::fs::remove_dir_all(self.0.with_extension("backups"));
        }
    }

    const TEST_KEY: [u8; crypto::KEY_BYTES] = [9; crypto::KEY_BYTES];

    pub(super) fn test_cipher() -> Cipher {
        Cipher::from_key(&TEST_KEY)
    }

    pub(super) fn open(path: &std::path::Path) -> History {
        History::open(path, test_cipher()).unwrap()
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
