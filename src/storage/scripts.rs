use super::*;

impl History {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::*;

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
}
