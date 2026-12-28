use super::*;

use crate::script_storage::{
    MAX_KEYS_PER_SCRIPT, MAX_TOTAL_BYTES_PER_SCRIPT, ScriptStorageError, StorageOperation,
    parse_call, validate_key, validate_value,
};

fn database_error(_: rusqlite::Error) -> ScriptStorageError {
    ScriptStorageError::Database
}

fn crypto_error(_: crypto::CryptoError) -> ScriptStorageError {
    ScriptStorageError::Crypto
}

impl History {
    pub(crate) fn script_storage_call(
        &self,
        script_id: i64,
        operation: &str,
        data: Option<&str>,
    ) -> Result<Option<String>, String> {
        let call = parse_call(operation, data).map_err(|error| error.to_string())?;
        match call.operation {
            StorageOperation::Get => self.script_storage_get(script_id, &call.key),
            StorageOperation::Set => self
                .script_storage_set(
                    script_id,
                    &call.key,
                    call.value.as_deref().unwrap_or_default(),
                )
                .map(|()| None),
            StorageOperation::Remove => self
                .script_storage_remove(script_id, &call.key)
                .map(|()| None),
        }
        .map_err(|error| error.to_string())
    }

    pub(crate) fn script_storage_get(
        &self,
        script_id: i64,
        key: &str,
    ) -> Result<Option<String>, ScriptStorageError> {
        validate_key(key)?;
        let stored: Option<(Vec<u8>, i64)> = self
            .connection
            .query_row(
                "SELECT value_cipher, byte_len FROM script_storage
                 WHERE script_id = ?1 AND key = ?2",
                params![script_id, key],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(database_error)?;
        let Some((sealed, byte_len)) = stored else {
            return Ok(None);
        };
        let value = self
            .cipher
            .open(&sealed, crypto::SCRIPT_STORAGE_VALUE)
            .map_err(crypto_error)?;
        if value.len() as i64 != byte_len {
            return Err(ScriptStorageError::Crypto);
        }
        Ok(Some(value))
    }

    pub(crate) fn script_storage_set(
        &self,
        script_id: i64,
        key: &str,
        value: &str,
    ) -> Result<(), ScriptStorageError> {
        validate_key(key)?;
        validate_value(value)?;
        let transaction = self
            .connection
            .unchecked_transaction()
            .map_err(database_error)?;
        let existing: Option<i64> = transaction
            .query_row(
                "SELECT byte_len FROM script_storage WHERE script_id = ?1 AND key = ?2",
                params![script_id, key],
                |row| row.get(0),
            )
            .optional()
            .map_err(database_error)?;
        let (count, total): (i64, i64) = transaction
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(byte_len), 0) FROM script_storage
                 WHERE script_id = ?1",
                [script_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(database_error)?;
        if existing.is_none() && count >= MAX_KEYS_PER_SCRIPT {
            return Err(ScriptStorageError::TooManyKeys);
        }
        let next_total = total - existing.unwrap_or(0) + value.len() as i64;
        if next_total > MAX_TOTAL_BYTES_PER_SCRIPT {
            return Err(ScriptStorageError::TotalTooLarge);
        }
        let sealed = self
            .cipher
            .seal(value, crypto::SCRIPT_STORAGE_VALUE)
            .map_err(crypto_error)?;
        transaction
            .execute(
                "INSERT INTO script_storage (script_id, key, value_cipher, byte_len)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(script_id, key) DO UPDATE
                 SET value_cipher = excluded.value_cipher, byte_len = excluded.byte_len",
                params![script_id, key, sealed, value.len() as i64],
            )
            .map_err(database_error)?;
        transaction.commit().map_err(database_error)
    }

    pub(crate) fn script_storage_remove(
        &self,
        script_id: i64,
        key: &str,
    ) -> Result<(), ScriptStorageError> {
        validate_key(key)?;
        self.connection
            .execute(
                "DELETE FROM script_storage WHERE script_id = ?1 AND key = ?2",
                params![script_id, key],
            )
            .map_err(database_error)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::*;

    fn save_script(history: &History, name: &str) -> i64 {
        history
            .save_typed_script(
                None,
                name,
                "",
                "export function main() { return 0; }",
                ScriptLanguage::JavaScript,
                None,
            )
            .unwrap()
            .unwrap()
    }

    #[test]
    fn script_storage_roundtrips_persists_and_encrypts_at_rest() {
        let db = TempDb::new();
        let id;
        {
            let history = open(&db.0);
            id = save_script(&history, "store");
            assert_eq!(history.script_storage_get(id, "missing").unwrap(), None);
            history
                .script_storage_set(id, "note", "segreto multiriga\nseconda riga")
                .unwrap();
            assert_eq!(
                history.script_storage_get(id, "note").unwrap().as_deref(),
                Some("segreto multiriga\nseconda riga")
            );
            let ciphertext: Vec<u8> = history
                .connection
                .query_row(
                    "SELECT value_cipher FROM script_storage
                     WHERE script_id = ?1 AND key = 'note'",
                    [id],
                    |row| row.get(0),
                )
                .unwrap();
            assert!(
                !ciphertext
                    .windows(b"segreto".len())
                    .any(|bytes| bytes == b"segreto")
            );
            assert_eq!(
                history.script_storage_get(id, "Note").unwrap(),
                None,
                "keys are case-sensitive"
            );
        }
        let history = open(&db.0);
        assert_eq!(
            history.script_storage_get(id, "note").unwrap().as_deref(),
            Some("segreto multiriga\nseconda riga")
        );
        history
            .script_storage_set(id, "note", "aggiornato")
            .unwrap();
        assert_eq!(
            history.script_storage_get(id, "note").unwrap().as_deref(),
            Some("aggiornato")
        );
        history.script_storage_remove(id, "note").unwrap();
        assert_eq!(history.script_storage_get(id, "note").unwrap(), None);
        history.script_storage_remove(id, "note").unwrap();
    }

    #[test]
    fn script_storage_enforces_key_value_and_quota_limits() {
        let db = TempDb::new();
        let history = open(&db.0);
        let id = save_script(&history, "limits");
        for key in ["", "con spazio", "a/b", "café"] {
            assert_eq!(
                history.script_storage_set(id, key, "v"),
                Err(ScriptStorageError::InvalidKey),
                "{key}"
            );
        }
        assert_eq!(
            history.script_storage_set(id, "big", &"x".repeat(64 * 1024 + 1)),
            Err(ScriptStorageError::ValueTooLarge)
        );
        assert_eq!(
            history
                .script_storage_set(id, &"k".repeat(65), "v")
                .unwrap_err(),
            ScriptStorageError::KeyTooLong
        );
        for index in 0..50 {
            history
                .script_storage_set(id, &format!("key{index}"), "value")
                .unwrap();
        }
        assert_eq!(
            history.script_storage_set(id, "key50", "value"),
            Err(ScriptStorageError::TooManyKeys)
        );
        history.script_storage_set(id, "key0", "updated").unwrap();

        let second = save_script(&history, "quota");
        let block = "x".repeat(64 * 1024);
        for index in 0..4 {
            history
                .script_storage_set(second, &format!("block{index}"), &block)
                .unwrap();
        }
        assert_eq!(
            history.script_storage_set(second, "overflow", "x"),
            Err(ScriptStorageError::TotalTooLarge)
        );
        history
            .script_storage_set(second, "block0", "small")
            .unwrap();
        history.script_storage_set(second, "overflow", "x").unwrap();
    }

    #[test]
    fn script_storage_survives_alias_edits_and_is_deleted_with_the_script() {
        let db = TempDb::new();
        let history = open(&db.0);
        let id = save_script(&history, "owned");
        history
            .script_storage_set(id, "token", "persistente")
            .unwrap();
        assert!(history.set_script_alias(id, Some(".own")).unwrap());
        assert_eq!(
            history.script_storage_get(id, "token").unwrap().as_deref(),
            Some("persistente")
        );
        history
            .save_typed_script(
                Some(id),
                "owned",
                "",
                "export function main() { return 1; }",
                ScriptLanguage::PowerShell,
                None,
            )
            .unwrap();
        assert_eq!(
            history.script_storage_get(id, "token").unwrap().as_deref(),
            Some("persistente")
        );
        assert!(history.delete_buddybar_script(id).unwrap());
        let remaining: i64 = history
            .connection
            .query_row(
                "SELECT COUNT(*) FROM script_storage WHERE script_id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(remaining, 0);
    }

    #[test]
    fn script_storage_host_calls_return_clear_errors_without_echoing_values() {
        let db = TempDb::new();
        let history = open(&db.0);
        let id = save_script(&history, "host");
        assert_eq!(
            history
                .script_storage_call(id, "storage.set", Some(r#"{"key":"k","value":"segreto"}"#))
                .unwrap(),
            None
        );
        assert_eq!(
            history
                .script_storage_call(id, "storage.get", Some(r#"{"key":"k"}"#))
                .unwrap()
                .as_deref(),
            Some("segreto")
        );
        assert_eq!(
            history
                .script_storage_call(id, "storage.remove", Some(r#"{"key":"k"}"#))
                .unwrap(),
            None
        );
        assert_eq!(
            history
                .script_storage_call(id, "storage.get", Some(r#"{"key":"bad key"}"#))
                .unwrap_err(),
            "Storage key must be 1-64 ASCII letters, digits, '.', '_' or '-'."
        );
        let error = history
            .script_storage_call(
                id,
                "storage.set",
                Some(&format!(
                    r#"{{"key":"big","value":"{}"}}"#,
                    "x".repeat(64 * 1024 + 1)
                )),
            )
            .unwrap_err();
        assert_eq!(error, "Storage value is too large (64 KiB maximum).");
        assert!(!error.contains("xxxx"));
        assert_eq!(
            history
                .script_storage_call(id, "storage.unknown", Some(r#"{"key":"k"}"#))
                .unwrap_err(),
            "Invalid storage request."
        );
    }
}
