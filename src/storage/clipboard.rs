use super::*;

impl History {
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

    pub(super) fn limit_removal_rows(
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

    pub(super) fn limit_impact_from_rows(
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
    pub(super) fn save_text_at(&mut self, text: &str, now: i64) -> rusqlite::Result<bool> {
        Ok(self.capture_text_at(text, now)?.is_some())
    }

    pub(crate) fn capture_text(&mut self, text: &str) -> rusqlite::Result<Option<SavedCapture>> {
        if !should_capture(true, false, text) {
            return Ok(None);
        }
        self.capture_text_at(text, unix_time_seconds()?)
    }

    pub(super) fn capture_text_at(
        &mut self,
        text: &str,
        now: i64,
    ) -> rusqlite::Result<Option<SavedCapture>> {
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

    pub(super) fn capture_image_at(
        &mut self,
        png: &[u8],
        now: i64,
    ) -> rusqlite::Result<Option<SavedCapture>> {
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

    pub(super) fn capture_payload_at(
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

    pub(super) fn entries_at(&self, now: i64) -> rusqlite::Result<Vec<Entry>> {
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
    pub(super) fn get_at(&self, id: i64, now: i64) -> rusqlite::Result<Option<Entry>> {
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
    pub(super) fn toggle_pin_at(&self, id: i64, now: i64) -> rusqlite::Result<Option<bool>> {
        Ok(self.toggle_pin_tracked_at(id, now)?.pinned)
    }

    pub(crate) fn toggle_pin_tracked(&self, id: i64) -> rusqlite::Result<TogglePinOutcome> {
        self.toggle_pin_tracked_at(id, unix_time_seconds()?)
    }

    pub(super) fn toggle_pin_tracked_at(
        &self,
        id: i64,
        now: i64,
    ) -> rusqlite::Result<TogglePinOutcome> {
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

    pub(super) fn expired_ids(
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

    pub(super) fn prune_expired_at(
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

    pub(super) fn merge_duplicate_history(
        connection: &Connection,
        cipher: &Cipher,
    ) -> rusqlite::Result<()> {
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
}

pub(super) fn stored_content_kind(
    row: &rusqlite::Row<'_>,
    index: usize,
) -> rusqlite::Result<ContentKind> {
    let key: String = row.get(index)?;
    Ok(ContentKind::from_storage_key(&key).unwrap_or(ContentKind::PlainText))
}

#[derive(Eq, Hash, PartialEq)]
pub(super) enum HistoryKey {
    Text(String),
    Image(Vec<u8>),
}

pub(super) const ENTRY_COLUMNS: &str = "id, payload_kind, payload_cipher, is_pinned, content_kind,
    captured_at, image_width, image_height, byte_len";

pub(super) fn stored_entry(cipher: &Cipher, row: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::{
        HISTORY_RETENTION_SECONDS, MAX_ENTRIES, MAX_ENTRY_BYTES, MAX_HISTORY_BYTES, matches_query,
    };
    use crate::history_cache::HistoryCache;
    use crate::storage::tests::*;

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
}
