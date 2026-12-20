use std::collections::HashSet;

pub(crate) const MAX_SNIPPET_BYTES: usize = 1024 * 1024;
const MAX_TAG_BYTES: usize = 64;
const MAX_TAGS: usize = 32;
const MAX_TAG_INPUT_BYTES: usize = 4096;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Tag {
    pub(crate) name: String,
    pub(crate) normalized: String,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct Identity {
    title: String,
    content: String,
    normalized_tags: Vec<String>,
}

impl Identity {
    pub(crate) fn new(title: &str, content: &str, tags: &[Tag]) -> Self {
        let mut normalized_tags = tags
            .iter()
            .map(|tag| tag.normalized.clone())
            .collect::<Vec<_>>();
        normalized_tags.sort_unstable();
        Self {
            title: title.to_owned(),
            content: content.to_owned(),
            normalized_tags,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Draft {
    pub(crate) title: String,
    pub(crate) content: String,
    pub(crate) tags: Vec<Tag>,
}

pub(crate) fn new_for_import(
    existing: impl IntoIterator<Item = Identity>,
    imported: Vec<Draft>,
) -> (Vec<Draft>, usize) {
    let mut seen = existing.into_iter().collect::<HashSet<_>>();
    let total = imported.len();
    let pending = imported
        .into_iter()
        .filter(|draft| seen.insert(Identity::new(&draft.title, &draft.content, &draft.tags)))
        .collect::<Vec<_>>();
    let skipped = total - pending.len();
    (pending, skipped)
}

pub(crate) fn draft(title: &str, content: &str, tags: &str) -> Option<Draft> {
    let title = title.trim();
    if title.is_empty()
        || content.trim().is_empty()
        || content.len() > MAX_SNIPPET_BYTES
        || tags.len() > MAX_TAG_INPUT_BYTES
    {
        return None;
    }

    let mut parsed_tags = Vec::new();
    for raw in tags.split(',') {
        let name = raw.trim().trim_start_matches('#').trim();
        if name.is_empty() {
            continue;
        }
        if name.len() > MAX_TAG_BYTES {
            return None;
        }
        let normalized = name.to_lowercase();
        if parsed_tags
            .iter()
            .any(|tag: &Tag| tag.normalized == normalized)
        {
            continue;
        }
        if parsed_tags.len() == MAX_TAGS {
            return None;
        }
        parsed_tags.push(Tag {
            name: name.to_owned(),
            normalized,
        });
    }

    Some(Draft {
        title: title.to_owned(),
        content: content.to_owned(),
        tags: parsed_tags,
    })
}

pub(crate) fn normalized_query(query: &str) -> String {
    query.to_lowercase()
}

pub(crate) fn matches_normalized(
    lower_title: &str,
    lower_content: &str,
    tags: &[(String, String)],
    normalized_query: &str,
) -> bool {
    let tag_query = normalized_query.trim_start_matches('#');
    normalized_query.is_empty()
        || lower_title.contains(normalized_query)
        || lower_content.contains(normalized_query)
        || (!tag_query.is_empty()
            && tags.iter().any(|(name, normalized)| {
                name.contains(tag_query) || normalized.contains(tag_query)
            }))
}

#[cfg(test)]
pub(crate) fn matches_query(title: &str, content: &str, tags: &[Tag], query: &str) -> bool {
    let lower_tags = tags
        .iter()
        .map(|tag| (tag.name.to_lowercase(), tag.normalized.clone()))
        .collect::<Vec<_>>();
    matches_normalized(
        &title.to_lowercase(),
        &content.to_lowercase(),
        &lower_tags,
        &normalized_query(query),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_trims_title_and_normalizes_deduplicates_hashtags() {
        let draft = draft(
            "  Greeting  ",
            " Hello\nthere ",
            "#Work, work, ##double, , #",
        )
        .unwrap();

        assert_eq!(draft.title, "Greeting");
        assert_eq!(draft.content, " Hello\nthere ");
        assert_eq!(
            draft.tags,
            vec![
                Tag {
                    name: "Work".into(),
                    normalized: "work".into(),
                },
                Tag {
                    name: "double".into(),
                    normalized: "double".into(),
                },
            ]
        );
    }

    #[test]
    fn draft_rejects_empty_required_fields_and_oversized_content() {
        assert!(draft("", "text", "").is_none());
        assert!(draft("title", " \n", "").is_none());
        assert!(draft("title", &"x".repeat(MAX_SNIPPET_BYTES + 1), "").is_none());
        let many_tags = (0..=MAX_TAGS)
            .map(|index| format!("tag{index}"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(draft("title", "text", &many_tags).is_none());
        assert!(draft("title", &"é".repeat(MAX_SNIPPET_BYTES / 2), "").is_some());
    }

    #[test]
    fn identity_compares_title_content_and_normalized_tags() {
        let first = draft("Firma", "Testo", "#Lavoro, #Email").unwrap();
        let same = draft("Firma", "Testo", "#email, #LAVORO").unwrap();
        let changed_content = draft("Firma", "Altro", "#Lavoro, #Email").unwrap();
        let changed_title = draft("Firma 2", "Testo", "#Lavoro, #Email").unwrap();

        assert_eq!(
            Identity::new(&first.title, &first.content, &first.tags),
            Identity::new(&same.title, &same.content, &same.tags)
        );
        assert_ne!(
            Identity::new(&first.title, &first.content, &first.tags),
            Identity::new(
                &changed_content.title,
                &changed_content.content,
                &changed_content.tags
            )
        );
        assert_ne!(
            Identity::new(&first.title, &first.content, &first.tags),
            Identity::new(
                &changed_title.title,
                &changed_title.content,
                &changed_title.tags
            )
        );
    }

    #[test]
    fn import_merge_skips_existing_and_repeated_snippets() {
        let existing = draft("Firma", "Testo", "#Lavoro").unwrap();
        let duplicate = draft("Firma", "Testo", "#lavoro").unwrap();
        let repeated = draft("Nuovo", "Altro", "#Casa").unwrap();
        let repeated_again = draft("Nuovo", "Altro", "#CASA").unwrap();
        let existing_key = Identity::new(&existing.title, &existing.content, &existing.tags);

        let (pending, skipped) =
            new_for_import([existing_key], vec![duplicate, repeated, repeated_again]);

        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].title, "Nuovo");
        assert_eq!(skipped, 2);
    }

    #[test]
    fn search_matches_title_content_and_tags_without_case_sensitivity() {
        let draft = draft("Firma", "Cordiali saluti", "#Lavoro, #email").unwrap();
        assert!(matches_query(
            &draft.title,
            &draft.content,
            &draft.tags,
            "FIR"
        ));
        assert!(matches_query(
            &draft.title,
            &draft.content,
            &draft.tags,
            "SALUTI"
        ));
        assert!(matches_query(
            &draft.title,
            &draft.content,
            &draft.tags,
            "lavor"
        ));
        assert!(matches_query(
            &draft.title,
            &draft.content,
            &draft.tags,
            "#LAVORO"
        ));
        assert!(!matches_query(
            &draft.title,
            &draft.content,
            &draft.tags,
            "missing"
        ));
    }
}
