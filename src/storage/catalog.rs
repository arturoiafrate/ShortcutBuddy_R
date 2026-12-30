use super::*;

impl History {
    pub(crate) fn catalog_backup_profiles(&self) -> rusqlite::Result<Vec<ProfileRecord>> {
        let mut statement = self.connection.prepare(
            "SELECT applications.app_name, applications.display_name,
                    COALESCE(applications.usage_count, 0),
                    shortcuts.keys_storage, shortcuts.description, shortcuts.category,
                    shortcuts.default_keys, COALESCE(shortcuts.starred, 0),
                    COALESCE(shortcuts.usage_count, 0)
             FROM applications
             LEFT JOIN shortcuts ON shortcuts.app_id = applications.id
             ORDER BY applications.display_name COLLATE NOCASE, applications.id,
                      shortcuts.starred DESC, shortcuts.usage_count DESC, shortcuts.id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<i64>>(7)?,
                row.get::<_, Option<i64>>(8)?,
            ))
        })?;
        let mut profiles: Vec<ProfileRecord> = Vec::new();
        for row in rows {
            let (
                app_name,
                display_name,
                usage_count,
                keys_storage,
                description,
                category,
                default_keys,
                starred,
                shortcut_usage,
            ) = row?;
            if profiles
                .last()
                .is_none_or(|profile| profile.app_name != app_name)
            {
                profiles.push(ProfileRecord {
                    app_name: app_name.clone(),
                    display_name,
                    usage_count,
                    shortcuts: Vec::new(),
                });
            }
            if let Some(keys_storage) = keys_storage {
                profiles
                    .last_mut()
                    .expect("profile was just inserted")
                    .shortcuts
                    .push(ShortcutRecord {
                        keys_storage: keys_storage.clone(),
                        description: description.unwrap_or_default(),
                        category,
                        default_keys: default_keys.unwrap_or(keys_storage),
                        starred: starred.unwrap_or(0) != 0,
                        usage_count: shortcut_usage.unwrap_or(0),
                    });
            }
        }
        Ok(profiles)
    }

    pub(crate) fn import_catalog_profile(&self, profile: &ProfileRecord) -> rusqlite::Result<bool> {
        let transaction = self.connection.unchecked_transaction()?;
        let exists: Option<i64> = transaction
            .query_row(
                "SELECT id FROM applications WHERE app_name = ?1 COLLATE NOCASE",
                [&profile.app_name],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_some() {
            return Ok(false);
        }
        transaction.execute(
            "INSERT INTO applications
             (app_name, display_name, user_defined, usage_count)
             VALUES (?1, ?2, 1, ?3)",
            params![profile.app_name, profile.display_name, profile.usage_count],
        )?;
        let app_id = transaction.last_insert_rowid();
        for shortcut in &profile.shortcuts {
            transaction.execute(
                "INSERT INTO shortcuts
                 (app_id, keys_storage, description, category, user_defined, default_keys,
                  usage_count, starred)
                 VALUES (?1, ?2, ?3, ?4, 1, ?5, ?6, ?7)",
                params![
                    app_id,
                    shortcut.keys_storage,
                    shortcut.description,
                    shortcut.category,
                    shortcut.default_keys,
                    shortcut.usage_count,
                    shortcut.starred
                ],
            )?;
        }
        transaction.commit()?;
        Ok(true)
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

    pub(super) fn catalog_profile_exists(&self, app_id: i64) -> rusqlite::Result<bool> {
        self.connection
            .query_row("SELECT 1 FROM applications WHERE id = ?1", [app_id], |_| {
                Ok(())
            })
            .optional()
            .map(|value| value.is_some())
    }

    pub(super) fn icon_revision(&self, app_id: i64) -> rusqlite::Result<Option<i64>> {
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::*;

    #[test]
    fn backup_profile_import_is_additive_and_round_trips() {
        let db = TempDb::new();
        let history = open(&db.0);
        let profile = ProfileRecord {
            app_name: "custom.exe".into(),
            display_name: "Custom".into(),
            usage_count: 4,
            shortcuts: vec![ShortcutRecord {
                keys_storage: "Ctrl+Shift+K".into(),
                description: "Custom action".into(),
                category: Some("Custom".into()),
                default_keys: "Ctrl+K".into(),
                starred: true,
                usage_count: 7,
            }],
        };
        assert!(history.import_catalog_profile(&profile).unwrap());
        assert!(!history.import_catalog_profile(&profile).unwrap());
        let exported = history
            .catalog_backup_profiles()
            .unwrap()
            .into_iter()
            .find(|item| item.app_name == "custom.exe")
            .unwrap();
        assert_eq!(exported.usage_count, 4);
        assert_eq!(exported.shortcuts[0].keys_storage, "Ctrl+Shift+K");
        assert_eq!(exported.shortcuts[0].category.as_deref(), Some("Custom"));
        assert!(exported.shortcuts[0].starred);
        assert_eq!(exported.shortcuts[0].usage_count, 7);
        let loaded = history.catalog_profile("custom.exe").unwrap().unwrap();
        assert!(loaded.user_defined);
        assert_eq!(loaded.shortcuts[0].default_keys, "Ctrl+K");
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
}
