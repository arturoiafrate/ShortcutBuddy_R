pub(crate) const MAX_ENTRY_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_ENTRIES: usize = 500;
pub(crate) const MAX_HISTORY_BYTES: usize = 10 * 1024 * 1024;
pub(crate) const HISTORY_RETENTION_SECONDS: i64 = 30 * 24 * 60 * 60;

pub(crate) fn expiration_cutoff(now: i64) -> i64 {
    now.saturating_sub(HISTORY_RETENTION_SECONDS)
}

pub(crate) fn should_capture(enabled: bool, paused: bool, text: &str) -> bool {
    enabled && !paused && !text.is_empty() && text.len() <= MAX_ENTRY_BYTES
}

pub(crate) fn matches_query(text: &str, query: &str) -> bool {
    query.is_empty() || text.to_lowercase().contains(&query.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_requires_enabled_unpaused_nonempty_text_within_byte_limit() {
        assert!(!should_capture(false, false, "text"));
        assert!(!should_capture(true, true, "text"));
        assert!(!should_capture(true, false, ""));
        assert!(should_capture(true, false, "text"));
        assert!(should_capture(true, false, &"x".repeat(MAX_ENTRY_BYTES)));
        assert!(!should_capture(
            true,
            false,
            &"x".repeat(MAX_ENTRY_BYTES + 1)
        ));
    }

    #[test]
    fn capture_limit_counts_utf8_bytes_not_characters() {
        let text = "é".repeat(MAX_ENTRY_BYTES / 2);
        assert_eq!(text.len(), MAX_ENTRY_BYTES);
        assert!(should_capture(true, false, &text));
        assert!(!should_capture(true, false, &(text + "é")));
    }

    #[test]
    fn search_is_unicode_case_insensitive_and_empty_query_matches_all() {
        assert!(matches_query("Über Café", "ÜBER"));
        assert!(matches_query("Straße", "STRAẞE"));
        assert!(matches_query("anything", ""));
        assert!(!matches_query("anything", "missing"));
    }

    #[test]
    fn expiration_cutoff_uses_a_saturating_thirty_day_window() {
        let now = 2_000_000_000;
        assert_eq!(expiration_cutoff(now), now - HISTORY_RETENTION_SECONDS);
        assert_eq!(expiration_cutoff(i64::MIN), i64::MIN);
    }
}
