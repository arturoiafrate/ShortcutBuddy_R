use super::*;

impl History {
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

    pub(super) fn save_snippet_at(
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

pub(super) fn insert_new_snippet(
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

pub(super) fn insert_snippet_tags(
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
    use super::*;
    use crate::storage::tests::*;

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
}
