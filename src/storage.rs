use std::path::Path;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use crate::clipboard::{MAX_ENTRIES, MAX_HISTORY_BYTES, should_capture};

pub(crate) struct History {
    connection: Connection,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Entry {
    pub(crate) id: i64,
    pub(crate) text: String,
}

impl History {
    pub(crate) fn open(path: impl AsRef<Path>) -> rusqlite::Result<Self> {
        let connection = Connection::open(path)?;
        let schema_version: i64 =
            connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if schema_version > 1 {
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
             PRAGMA user_version = 1;
             COMMIT;",
        )?;
        Ok(Self { connection })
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

    pub(crate) fn save_text(&mut self, text: &str) -> rusqlite::Result<bool> {
        if !should_capture(true, false, text) {
            return Ok(false);
        }

        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute("DELETE FROM clipboard_history WHERE text = ?1", [text])?;
        transaction.execute(
            "INSERT INTO clipboard_history (text, byte_len) VALUES (?1, ?2)",
            params![text, text.len() as i64],
        )?;
        transaction.execute(
            "DELETE FROM clipboard_history
             WHERE id NOT IN (
                 SELECT id FROM clipboard_history ORDER BY id DESC LIMIT ?1
             )",
            [MAX_ENTRIES as i64],
        )?;
        loop {
            let total_bytes: i64 = transaction.query_row(
                "SELECT COALESCE(SUM(byte_len), 0) FROM clipboard_history",
                [],
                |row| row.get(0),
            )?;
            if total_bytes <= MAX_HISTORY_BYTES as i64 {
                break;
            }
            transaction.execute(
                "DELETE FROM clipboard_history
                 WHERE id = (SELECT id FROM clipboard_history ORDER BY id ASC LIMIT 1)",
                [],
            )?;
        }
        transaction.commit()?;
        Ok(true)
    }

    pub(crate) fn entries(&self) -> rusqlite::Result<Vec<Entry>> {
        let mut statement = self
            .connection
            .prepare("SELECT id, text FROM clipboard_history ORDER BY id DESC")?;
        statement
            .query_map([], |row| {
                Ok(Entry {
                    id: row.get(0)?,
                    text: row.get(1)?,
                })
            })?
            .collect()
    }

    pub(crate) fn get(&self, id: i64) -> rusqlite::Result<Option<Entry>> {
        self.connection
            .query_row(
                "SELECT id, text FROM clipboard_history WHERE id = ?1",
                [id],
                |row| {
                    Ok(Entry {
                        id: row.get(0)?,
                        text: row.get(1)?,
                    })
                },
            )
            .optional()
    }

    pub(crate) fn remove(&self, id: i64) -> rusqlite::Result<bool> {
        Ok(self
            .connection
            .execute("DELETE FROM clipboard_history WHERE id = ?1", [id])?
            != 0)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    use super::*;
    use crate::clipboard::{MAX_ENTRY_BYTES, matches_query};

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
        }
    }

    #[test]
    fn entries_persist_and_search_is_unicode_case_insensitive() {
        let db = TempDb::new();
        let mut history = History::open(&db.0).unwrap();
        assert!(history.save_text("Über Café").unwrap());
        drop(history);

        let history = History::open(&db.0).unwrap();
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
    fn duplicate_moves_to_top_without_creating_another_entry() {
        let db = TempDb::new();
        let mut history = History::open(&db.0).unwrap();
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
    fn removes_only_the_requested_entry_and_ignores_unknown_ids() {
        let db = TempDb::new();
        let mut history = History::open(&db.0).unwrap();
        history.save_text("first").unwrap();
        history.save_text("second").unwrap();
        let first = history
            .entries()
            .unwrap()
            .into_iter()
            .find(|entry| entry.text == "first")
            .unwrap();

        assert!(history.remove(first.id).unwrap());
        assert!(!history.remove(first.id).unwrap());
        assert_eq!(history.entries().unwrap().len(), 1);
        assert_eq!(history.entries().unwrap()[0].text, "second");
    }

    #[test]
    fn capture_preference_defaults_off_and_persists() {
        let db = TempDb::new();
        {
            let history = History::open(&db.0).unwrap();
            assert!(!history.capture_enabled().unwrap());
            history.set_capture_enabled(true).unwrap();
        }
        assert!(History::open(&db.0).unwrap().capture_enabled().unwrap());
    }

    #[test]
    fn enforces_entry_count_and_total_byte_limits() {
        let db = TempDb::new();
        let mut history = History::open(&db.0).unwrap();
        for index in 0..=MAX_ENTRIES {
            history.save_text(&format!("entry-{index}")).unwrap();
        }
        assert_eq!(history.entries().unwrap().len(), MAX_ENTRIES);

        let large_db = TempDb::new();
        let mut large_history = History::open(&large_db.0).unwrap();
        for index in 0..11 {
            let prefix = format!("{index}:");
            let text = format!("{prefix}{}", "x".repeat(MAX_ENTRY_BYTES - prefix.len()));
            assert!(large_history.save_text(&text).unwrap());
        }
        let entries = large_history.entries().unwrap();
        assert_eq!(entries.len(), 10);
        let bytes: usize = entries.iter().map(|entry| entry.text.len()).sum();
        assert!(bytes <= MAX_HISTORY_BYTES);
        assert!(entries.iter().all(|entry| !entry.text.starts_with("0:")));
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
        let mut history = History::open(&db.0).unwrap();
        history.save_text("keep me").unwrap();
        history
            .connection
            .execute_batch(
                "CREATE TRIGGER reject_insert BEFORE INSERT ON clipboard_history
                 BEGIN SELECT RAISE(ABORT, 'test failure'); END;",
            )
            .unwrap();

        assert!(history.save_text("keep me").is_err());
        assert_eq!(history.entries().unwrap()[0].text, "keep me");
    }
}
