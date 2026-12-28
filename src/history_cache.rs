use std::collections::HashSet;

use crate::clipboard;
use crate::snippets;
use crate::storage::{Entry, SavedCapture, Snippet};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum KindFilter {
    #[default]
    All,
    Text,
    Image,
}

impl KindFilter {
    pub(crate) fn next(self) -> Self {
        match self {
            Self::All => Self::Text,
            Self::Text => Self::Image,
            Self::Image => Self::All,
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::All => crate::lang::t("Filtro: tutte"),
            Self::Text => crate::lang::t("Filtro: testo"),
            Self::Image => crate::lang::t("Filtro: immagini"),
        }
    }
}

#[derive(Default)]
pub(crate) struct HistoryCache {
    entries: Vec<CachedEntry>,
    snippets: Vec<CachedSnippet>,
}

struct CachedEntry {
    entry: Entry,
    lower_text: String,
}

struct CachedSnippet {
    snippet: Snippet,
    lower_title: String,
    lower_content: String,
    tags: Vec<(String, String)>,
}

impl CachedEntry {
    fn new(entry: Entry) -> Self {
        Self {
            lower_text: entry.text.to_lowercase(),
            entry,
        }
    }
}

impl CachedSnippet {
    fn new(snippet: Snippet) -> Self {
        Self {
            lower_title: snippet.title.to_lowercase(),
            lower_content: snippet.content.to_lowercase(),
            tags: snippet
                .tags
                .iter()
                .map(|tag| (tag.name.to_lowercase(), tag.normalized.clone()))
                .collect(),
            snippet,
        }
    }
}

impl HistoryCache {
    pub(crate) fn new(entries: Vec<Entry>, snippets: Vec<Snippet>) -> Self {
        let mut cache = Self {
            entries: entries.into_iter().map(CachedEntry::new).collect(),
            snippets: snippets.into_iter().map(CachedSnippet::new).collect(),
        };
        cache.sort_entries();
        cache.sort_snippets();
        cache
    }

    pub(crate) fn entry(&self, index: usize) -> Option<&Entry> {
        self.entries.get(index).map(|cached| &cached.entry)
    }

    pub(crate) fn snippet(&self, index: usize) -> Option<&Snippet> {
        self.snippets.get(index).map(|cached| &cached.snippet)
    }

    pub(crate) fn filter_entries(&self, query: &str) -> Vec<usize> {
        self.filter_entries_by_kind(query, KindFilter::All)
    }

    pub(crate) fn filter_entries_by_kind(&self, query: &str, kind: KindFilter) -> Vec<usize> {
        let query = clipboard::normalized_query(query);
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, cached)| {
                let kind_matches = match kind {
                    KindFilter::All => true,
                    KindFilter::Text => cached.entry.image.is_none(),
                    KindFilter::Image => cached.entry.image.is_some(),
                };
                kind_matches && clipboard::matches_normalized(&cached.lower_text, &query)
            })
            .map(|(index, _)| index)
            .collect()
    }

    pub(crate) fn filter_snippets(&self, query: &str) -> Vec<usize> {
        let query = snippets::normalized_query(query);
        self.snippets
            .iter()
            .enumerate()
            .filter(|(_, cached)| {
                snippets::matches_normalized(
                    &cached.lower_title,
                    &cached.lower_content,
                    &cached.tags,
                    &query,
                )
            })
            .map(|(index, _)| index)
            .collect()
    }

    pub(crate) fn first_unpinned_entry(&self) -> usize {
        self.entries
            .iter()
            .position(|cached| !cached.entry.pinned)
            .unwrap_or(0)
    }

    pub(crate) fn position_of_entry(&self, indices: &[usize], id: i64, fallback: usize) -> usize {
        indices
            .iter()
            .position(|&index| self.entry(index).is_some_and(|entry| entry.id == id))
            .unwrap_or_else(|| fallback.min(indices.len().saturating_sub(1)))
    }

    pub(crate) fn position_of_snippet(&self, indices: &[usize], id: i64, fallback: usize) -> usize {
        indices
            .iter()
            .position(|&index| self.snippet(index).is_some_and(|snippet| snippet.id == id))
            .unwrap_or(fallback)
    }

    pub(crate) fn apply_capture(&mut self, saved: SavedCapture) {
        let removed = saved.removed_ids.into_iter().collect::<HashSet<_>>();
        self.entries
            .retain(|cached| !removed.contains(&cached.entry.id));
        self.entries.push(CachedEntry::new(saved.entry));
        self.sort_entries();
    }

    pub(crate) fn remove_unpinned_entries(&mut self) {
        self.entries.retain(|cached| cached.entry.pinned);
    }

    pub(crate) fn remove_entry(&mut self, id: i64) -> bool {
        let before = self.entries.len();
        self.entries.retain(|cached| cached.entry.id != id);
        self.entries.len() != before
    }

    pub(crate) fn set_pinned(&mut self, id: i64, pinned: bool) {
        if let Some(cached) = self.entries.iter_mut().find(|cached| cached.entry.id == id) {
            cached.entry.pinned = pinned;
            self.sort_entries();
        }
    }

    pub(crate) fn replace_entry(&mut self, entry: Entry) {
        if let Some(cached) = self
            .entries
            .iter_mut()
            .find(|cached| cached.entry.id == entry.id)
        {
            *cached = CachedEntry::new(entry);
        }
    }

    pub(crate) fn prune_expired(&mut self, cutoff: i64) {
        self.entries
            .retain(|cached| cached.entry.pinned || cached.entry.captured_at > cutoff);
    }

    pub(crate) fn upsert_snippet(&mut self, snippet: Snippet) {
        self.snippets
            .retain(|cached| cached.snippet.id != snippet.id);
        self.snippets.push(CachedSnippet::new(snippet));
        self.sort_snippets();
    }

    pub(crate) fn remove_snippet(&mut self, id: i64) -> bool {
        let before = self.snippets.len();
        self.snippets.retain(|cached| cached.snippet.id != id);
        self.snippets.len() != before
    }

    fn sort_entries(&mut self) {
        self.entries.sort_by(|left, right| {
            right
                .entry
                .pinned
                .cmp(&left.entry.pinned)
                .then_with(|| right.entry.id.cmp(&left.entry.id))
        });
    }

    fn sort_snippets(&mut self) {
        self.snippets.sort_by(|left, right| {
            right
                .snippet
                .updated_at
                .cmp(&left.snippet.updated_at)
                .then_with(|| right.snippet.id.cmp(&left.snippet.id))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::ContentKind;
    use crate::snippets::Tag;

    fn entry(id: i64, text: &str, pinned: bool, captured_at: i64) -> Entry {
        Entry {
            id,
            text: text.into(),
            kind: ContentKind::PlainText,
            image: None,
            pinned,
            captured_at,
        }
    }

    fn snippet(id: i64, title: &str, content: &str, updated_at: i64) -> Snippet {
        Snippet {
            id,
            title: title.into(),
            content: content.into(),
            kind: ContentKind::PlainText,
            created_at: updated_at,
            updated_at,
            tags: vec![Tag {
                name: "Lavoro".into(),
                normalized: "lavoro".into(),
            }],
        }
    }

    #[test]
    fn filters_match_the_domain_rules_without_recomputing_lowercase_text() {
        let cache = HistoryCache::new(
            vec![entry(1, "Über Café", false, 0), entry(2, "Straße", true, 0)],
            vec![snippet(1, "Firma", "Cordiali saluti", 1)],
        );

        for query in ["", "ÜBER", "café", "missing", "STRASSE"] {
            let expected = cache
                .entries
                .iter()
                .enumerate()
                .filter(|(_, cached)| clipboard::matches_query(&cached.entry.text, query))
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            assert_eq!(cache.filter_entries(query), expected);
        }
        for query in ["", "FIR", "saluti", "#LAVORO", "lavoro", "missing", "#"] {
            let expected = cache
                .snippets
                .iter()
                .enumerate()
                .filter(|(_, cached)| {
                    snippets::matches_query(
                        &cached.snippet.title,
                        &cached.snippet.content,
                        &cached.snippet.tags,
                        query,
                    )
                })
                .map(|(index, _)| index)
                .collect::<Vec<_>>();
            assert_eq!(cache.filter_snippets(query), expected);
        }
    }

    #[test]
    fn captures_remove_trimmed_and_duplicate_ids_and_keep_pinned_order() {
        let mut cache = HistoryCache::new(
            vec![
                entry(3, "pinned", true, 100),
                entry(2, "dup", false, 100),
                entry(1, "old", false, 100),
            ],
            Vec::new(),
        );
        assert_eq!(cache.first_unpinned_entry(), 1);

        cache.apply_capture(SavedCapture {
            entry: entry(4, "dup", true, 200),
            removed_ids: vec![2, 1],
        });
        let visible = cache
            .filter_entries("")
            .into_iter()
            .filter_map(|index| cache.entry(index).map(|entry| entry.id))
            .collect::<Vec<_>>();
        assert_eq!(visible, [4, 3]);

        cache.set_pinned(3, false);
        let visible = cache
            .filter_entries("")
            .into_iter()
            .filter_map(|index| cache.entry(index).map(|entry| entry.id))
            .collect::<Vec<_>>();
        assert_eq!(visible, [4, 3]);

        cache.prune_expired(150);
        assert_eq!(
            cache
                .filter_entries("")
                .into_iter()
                .filter_map(|index| cache.entry(index).map(|entry| entry.id))
                .collect::<Vec<_>>(),
            [4],
            "expired unpinned entries are pruned and pinned entries stay"
        );
        assert!(cache.remove_entry(4));
        assert!(!cache.remove_entry(4));
        assert!(cache.filter_entries("").is_empty());
    }

    #[test]
    fn replacing_entry_text_keeps_order_and_refreshes_search() {
        let mut cache = HistoryCache::new(
            vec![entry(2, "Second", false, 0), entry(1, "First", true, 0)],
            Vec::new(),
        );
        cache.replace_entry(Entry {
            id: 2,
            text: "{\"edited\": true}".into(),
            kind: ContentKind::Json,
            image: None,
            pinned: false,
            captured_at: 0,
        });

        let order = cache
            .filter_entries("")
            .into_iter()
            .filter_map(|index| {
                cache
                    .entry(index)
                    .map(|entry| (entry.id, entry.text.as_str()))
            })
            .collect::<Vec<_>>();
        assert_eq!(order, [(1, "First"), (2, "{\"edited\": true}")]);
        assert!(cache.filter_entries("second").is_empty());
        let matches = cache.filter_entries("EDITED");
        assert_eq!(matches.len(), 1);
        assert_eq!(cache.entry(matches[0]).unwrap().kind, ContentKind::Json);
    }

    #[test]
    fn image_entries_match_only_the_empty_query() {
        let mut image = entry(1, "", false, 0);
        image.image = Some(crate::clipboard::ImageInfo {
            width: 10,
            height: 20,
            byte_len: 24,
        });
        let cache = HistoryCache::new(vec![image, entry(2, "text", false, 0)], Vec::new());
        assert_eq!(cache.filter_entries("").len(), 2);
        let text_only = cache.filter_entries("text");
        assert_eq!(text_only.len(), 1);
        assert_eq!(cache.entry(text_only[0]).unwrap().id, 2);
        assert!(cache.filter_entries("immagine").is_empty());
    }

    #[test]
    fn snippet_upsert_reorders_and_delete_tracks_latest_update() {
        let mut cache = HistoryCache::new(
            Vec::new(),
            vec![
                snippet(1, "First", "body", 10),
                snippet(2, "Second", "body", 20),
            ],
        );
        cache.upsert_snippet(snippet(1, "First", "changed", 30));
        let ids = cache
            .filter_snippets("changed")
            .into_iter()
            .filter_map(|index| cache.snippet(index).map(|snippet| snippet.id))
            .collect::<Vec<_>>();
        assert_eq!(ids, [1]);

        assert!(cache.remove_snippet(1));
        assert!(!cache.remove_snippet(1));
        assert_eq!(
            cache
                .filter_snippets("")
                .into_iter()
                .filter_map(|index| cache.snippet(index).map(|snippet| snippet.id))
                .collect::<Vec<_>>(),
            [2]
        );
    }

    #[test]
    fn selection_follows_the_pinned_id_or_clamps_to_the_filtered_results() {
        let cache = HistoryCache::new(
            vec![entry(1, "pinned", true, 0), entry(2, "selected", false, 0)],
            Vec::new(),
        );
        let all = cache.filter_entries("");
        assert_eq!(cache.position_of_entry(&all, 2, 0), 1);
        let filtered = cache.filter_entries("pinned");
        assert_eq!(cache.position_of_entry(&filtered, 2, 5), 0);
        assert_eq!(cache.position_of_entry(&[], 2, 3), 0);
    }
}
