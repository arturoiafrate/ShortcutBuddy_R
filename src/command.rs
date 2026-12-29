pub(crate) fn prefix_tail<'a>(query: &'a str, prefix: &str) -> Option<&'a str> {
    let head = query.get(..prefix.len())?;
    if !head.eq_ignore_ascii_case(prefix) {
        return None;
    }
    let rest = &query[prefix.len()..];
    if rest.is_empty() {
        return Some("");
    }
    if !rest.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    Some(rest)
}

pub(crate) fn parse_command<'a>(query: &'a str, prefix: &str) -> Option<&'a str> {
    Some(prefix_tail(query, prefix)?.trim())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReferenceInput<'a> {
    Plain,
    List,
    Completing { partial: &'a str },
    Resolved { name: &'a str, rest: &'a str },
}

pub(crate) fn reference_input(tail: &str) -> ReferenceInput<'_> {
    let trimmed = tail.trim_start();
    if trimmed.is_empty() {
        return ReferenceInput::List;
    }
    let Some(rest) = trimmed.strip_prefix('@') else {
        return ReferenceInput::Plain;
    };
    let Some(index) = rest.find(char::is_whitespace) else {
        return ReferenceInput::Completing { partial: rest };
    };
    let name = &rest[..index];
    if name.is_empty() {
        return ReferenceInput::Completing { partial: "" };
    }
    ReferenceInput::Resolved {
        name,
        rest: rest[index..].trim_start(),
    }
}

pub(crate) fn alias_suffix(partial: &str, alias: &str) -> Option<String> {
    let lower_partial = partial.to_lowercase();
    if !alias.to_lowercase().starts_with(&lower_partial) {
        return None;
    }
    let typed_chars = partial.chars().count();
    let head: String = alias.chars().take(typed_chars).collect();
    if head.to_lowercase() != lower_partial {
        return None;
    }
    Some(alias.chars().skip(typed_chars).collect())
}

// Returns the non-empty suffix of `candidate` after a case-insensitive prefix `query`.
pub(crate) fn completion_suffix(query: &str, candidate: &str) -> Option<String> {
    (!query.is_empty())
        .then(|| alias_suffix(query, candidate))
        .flatten()
        .filter(|suffix| !suffix.is_empty())
}

pub(crate) fn first_alias_suffix(partial: &str, aliases: &[&str]) -> Option<String> {
    aliases
        .iter()
        .find_map(|alias| alias_suffix(partial, alias))
}

pub(crate) fn reference_matches(partial: &str, aliases: &[&str]) -> bool {
    let lower = partial.to_lowercase();
    aliases
        .iter()
        .any(|alias| alias.to_lowercase().starts_with(&lower))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_tail_keeps_whitespace_and_requires_a_separator() {
        assert_eq!(prefix_tail(".ask", ".ask"), Some(""));
        assert_eq!(prefix_tail(".ASK  ciao", ".ask"), Some("  ciao"));
        assert_eq!(prefix_tail(".askciao", ".ask"), None);
        assert_eq!(prefix_tail(".ask ciao", ".ask"), Some(" ciao"));
    }

    #[test]
    fn reference_input_separates_list_completion_resolution_and_plain_text() {
        assert_eq!(reference_input(""), ReferenceInput::List);
        assert_eq!(reference_input("   "), ReferenceInput::List);
        assert_eq!(
            reference_input(" @chatgpt domanda"),
            ReferenceInput::Resolved {
                name: "chatgpt",
                rest: "domanda"
            }
        );
        assert_eq!(
            reference_input(" @chatgpt "),
            ReferenceInput::Resolved {
                name: "chatgpt",
                rest: ""
            }
        );
        assert_eq!(
            reference_input(" @ch"),
            ReferenceInput::Completing { partial: "ch" }
        );
        assert_eq!(
            reference_input(" @"),
            ReferenceInput::Completing { partial: "" }
        );
        assert_eq!(reference_input(" domanda"), ReferenceInput::Plain);
    }

    #[test]
    fn completion_suffix_requires_a_nonempty_prefix_with_remaining_text() {
        assert_eq!(completion_suffix("ch", "chatgpt").as_deref(), Some("atgpt"));
        assert_eq!(completion_suffix("CHATGPT", "chatgpt"), None);
        assert_eq!(completion_suffix("", "chatgpt"), None);
        assert_eq!(completion_suffix("x", "chatgpt"), None);
    }

    #[test]
    fn alias_completion_matches_case_insensitively_and_keeps_the_suffix() {
        assert_eq!(alias_suffix("ch", "chatgpt").as_deref(), Some("atgpt"));
        assert_eq!(alias_suffix("CHATGPT", "chatgpt").as_deref(), Some(""));
        assert_eq!(alias_suffix("x", "chatgpt"), None);
        assert_eq!(alias_suffix("", "chatgpt").as_deref(), Some("chatgpt"));
        assert_eq!(
            first_alias_suffix("ch", &["openai", "chatgpt"]).as_deref(),
            Some("atgpt")
        );
        assert!(reference_matches("CH", &["openai", "chatgpt"]));
        assert!(!reference_matches("zz", &["openai", "chatgpt"]));
    }
}
