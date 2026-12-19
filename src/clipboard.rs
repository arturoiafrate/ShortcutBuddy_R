pub(crate) const MAX_ENTRY_BYTES: usize = 1024 * 1024;
pub(crate) const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const MAX_IMAGE_DIMENSION: u32 = 16_384;
pub(crate) const MAX_IMAGE_PIXELS: u64 = 16 * 1024 * 1024;
pub(crate) const MAX_ENTRIES: usize = 500;
pub(crate) const MAX_HISTORY_BYTES: usize = 10 * 1024 * 1024;
pub(crate) const HISTORY_RETENTION_SECONDS: i64 = 30 * 24 * 60 * 60;
const JSON_SHAPE_LIMIT: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ImageInfo {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) byte_len: usize,
}

pub(crate) fn image_info(png: &[u8]) -> Option<ImageInfo> {
    if png.len() < 24 || png.len() > MAX_IMAGE_BYTES {
        return None;
    }
    if &png[..8] != b"\x89PNG\r\n\x1a\n" || &png[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(png[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(png[20..24].try_into().ok()?);
    if width == 0
        || height == 0
        || width > MAX_IMAGE_DIMENSION
        || height > MAX_IMAGE_DIMENSION
        || u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS
    {
        return None;
    }
    Some(ImageInfo {
        width,
        height,
        byte_len: png.len(),
    })
}

pub(crate) fn should_capture_image(enabled: bool, paused: bool, png: &[u8]) -> bool {
    enabled && !paused && image_info(png).is_some()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ClipboardRules {
    pub(crate) max_entries: usize,
    pub(crate) max_history_bytes: usize,
    pub(crate) retention_seconds: i64,
}

impl Default for ClipboardRules {
    fn default() -> Self {
        Self {
            max_entries: MAX_ENTRIES,
            max_history_bytes: MAX_HISTORY_BYTES,
            retention_seconds: HISTORY_RETENTION_SECONDS,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LimitKind {
    RetentionDays,
    MaxEntries,
    MaxHistoryMib,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct LimitImpact {
    pub(crate) removed_count: usize,
    pub(crate) removed_bytes: i64,
    pub(crate) pinned_exceeded: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ContentKind {
    Json,
    Xml,
    Code,
    Link,
    Email,
    PlainText,
}

impl ContentKind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Xml => "XML/HTML",
            Self::Code => "Codice",
            Self::Link => "Link",
            Self::Email => "Email",
            Self::PlainText => "Testo",
        }
    }

    pub(crate) fn is_monospace(self) -> bool {
        matches!(self, Self::Json | Self::Xml | Self::Code)
    }

    pub(crate) fn storage_key(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Xml => "xml",
            Self::Code => "code",
            Self::Link => "link",
            Self::Email => "email",
            Self::PlainText => "text",
        }
    }

    pub(crate) fn from_storage_key(value: &str) -> Option<Self> {
        match value {
            "json" => Some(Self::Json),
            "xml" => Some(Self::Xml),
            "code" => Some(Self::Code),
            "link" => Some(Self::Link),
            "email" => Some(Self::Email),
            "text" => Some(Self::PlainText),
            _ => None,
        }
    }
}

pub(crate) fn detect_kind(text: &str) -> ContentKind {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        ContentKind::PlainText
    } else if is_link(trimmed) {
        ContentKind::Link
    } else if looks_like_json(trimmed) {
        ContentKind::Json
    } else if looks_like_xml(trimmed) {
        ContentKind::Xml
    } else if is_email(trimmed) {
        ContentKind::Email
    } else if looks_like_code(trimmed) {
        ContentKind::Code
    } else {
        ContentKind::PlainText
    }
}

fn starts_with_ignore_ascii_case(text: &str, prefix: &str) -> bool {
    text.len() >= prefix.len()
        && text.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

fn is_link(text: &str) -> bool {
    (starts_with_ignore_ascii_case(text, "https://")
        || starts_with_ignore_ascii_case(text, "http://"))
        && !text.chars().any(char::is_whitespace)
}

fn looks_like_json(text: &str) -> bool {
    let bracketed = (text.starts_with('{') && text.ends_with('}'))
        || (text.starts_with('[') && text.ends_with(']'));
    if !bracketed {
        return false;
    }
    // shortcut: over 64 KiB only the shape is checked, upgrade if exact validation matters.
    text.len() > JSON_SHAPE_LIMIT || serde_json::from_str::<serde_json::Value>(text).is_ok()
}

fn looks_like_xml(text: &str) -> bool {
    if !text.starts_with('<') || !text.ends_with('>') {
        return false;
    }
    let Some(end) = text.find('>') else {
        return false;
    };
    let tag = &text[1..end];
    let bytes = tag.as_bytes();
    let Some(&first) = bytes.first() else {
        return false;
    };
    if matches!(first, b'!' | b'?') {
        return true;
    }
    if first == b'/' {
        let rest = &tag[1..];
        let Some(name_len) = xml_tag_name_len(rest.as_bytes()) else {
            return false;
        };
        return rest[name_len..].chars().all(char::is_whitespace);
    }
    let Some(name_len) = xml_tag_name_len(bytes) else {
        return false;
    };
    let rest = &tag[name_len..];
    rest.is_empty() || rest == "/" || (rest.starts_with(char::is_whitespace) && !rest.contains('<'))
}

fn xml_tag_name_len(bytes: &[u8]) -> Option<usize> {
    if !bytes.first().is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    let mut len = 1;
    while len < bytes.len()
        && (bytes[len].is_ascii_alphanumeric() || matches!(bytes[len], b'_' | b':' | b'.' | b'-'))
    {
        len += 1;
    }
    Some(len)
}

fn is_email(text: &str) -> bool {
    if text.chars().any(char::is_whitespace) {
        return false;
    }
    let mut parts = text.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    if local.is_empty() || domain.is_empty() {
        return false;
    }
    let Some((host, tld)) = domain.rsplit_once('.') else {
        return false;
    };
    !host.is_empty() && !tld.is_empty()
}

const CODE_PREFIXES: &[&str] = &[
    "fn ",
    "pub fn ",
    "pub struct ",
    "struct ",
    "enum ",
    "impl ",
    "use ",
    "mod ",
    "let ",
    "const ",
    "static ",
    "def ",
    "class ",
    "function ",
    "import ",
    "var ",
    "package ",
    "#include",
    "#define",
    "using ",
    "namespace ",
    "<?php",
    "//",
    "/*",
    "-- ",
];

fn looks_like_code(text: &str) -> bool {
    if let Some(first) = text.lines().map(str::trim).find(|line| !line.is_empty())
        && CODE_PREFIXES.iter().any(|prefix| first.starts_with(prefix))
    {
        return true;
    }
    if looks_like_sql(text) {
        return true;
    }
    let mut brace_lines = 0usize;
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if line.ends_with(';')
            && line
                .chars()
                .any(|character| matches!(character, '(' | ')' | '=' | '{' | '}'))
        {
            return true;
        }
        if line.ends_with('{') || line.ends_with('}') {
            brace_lines += 1;
        }
    }
    if brace_lines >= 2
        && text
            .chars()
            .any(|character| matches!(character, ';' | '(' | ')'))
    {
        return true;
    }
    const OPERATORS: &[&str] = &["=>", "->", "::", ":=", "==", "!=", "&&", "||"];
    OPERATORS.iter().any(|operator| text.contains(operator))
        && text
            .chars()
            .any(|character| matches!(character, '{' | '}' | ';' | '(' | ')'))
}

fn looks_like_sql(text: &str) -> bool {
    let Some(first_word) = text.split_whitespace().next() else {
        return false;
    };
    if !matches!(
        first_word.to_ascii_lowercase().as_str(),
        "select" | "insert" | "update" | "delete" | "create"
    ) {
        return false;
    }
    let flat = text
        .split_whitespace()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join(" ");
    let leader = if let Some(rest) = flat.strip_prefix("select ") {
        rest.contains(" from ")
    } else if let Some(rest) = flat.strip_prefix("update ") {
        rest.contains(" set ")
    } else {
        flat.starts_with("insert into ")
            || flat.starts_with("delete from ")
            || flat.starts_with("create table ")
    };
    leader && (flat.contains(';') || flat.contains(" where ") || flat.contains(" values "))
}

pub(crate) fn expiration_cutoff(now: i64, retention_seconds: i64) -> i64 {
    now.saturating_sub(retention_seconds)
}

pub(crate) fn should_capture(enabled: bool, paused: bool, text: &str) -> bool {
    enabled && !paused && !text.is_empty() && text.len() <= MAX_ENTRY_BYTES
}

pub(crate) fn dedup_key(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim_end()
        .to_owned()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EditTextError {
    Empty,
    TooLarge,
}

pub(crate) fn validate_edit_text(text: &str) -> Result<(), EditTextError> {
    if text.is_empty() {
        Err(EditTextError::Empty)
    } else if text.len() > MAX_ENTRY_BYTES {
        Err(EditTextError::TooLarge)
    } else {
        Ok(())
    }
}

pub(crate) fn normalized_query(query: &str) -> String {
    query.to_lowercase()
}

pub(crate) fn matches_normalized(lower_text: &str, normalized_query: &str) -> bool {
    normalized_query.is_empty() || lower_text.contains(normalized_query)
}

#[cfg(test)]
pub(crate) fn matches_query(text: &str, query: &str) -> bool {
    matches_normalized(&text.to_lowercase(), &normalized_query(query))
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
    fn dedup_key_normalizes_line_endings_and_trailing_whitespace_only() {
        assert_eq!(dedup_key("x\r\n"), dedup_key("x"));
        assert_eq!(dedup_key("a\r\nb\u{00a0}\r"), dedup_key("a\nb"));
        assert_eq!(dedup_key("a\rb"), dedup_key("a\nb"));
        assert_ne!(dedup_key(" x"), dedup_key("x"));
        assert_ne!(dedup_key("a b"), dedup_key("a  b"));
        assert_ne!(dedup_key("Ab"), dedup_key("ab"));
    }

    #[test]
    fn image_info_accepts_png_headers_within_size_dimension_and_pixel_limits() {
        let header = |width: u32, height: u32, len: usize| {
            let mut png = vec![0u8; len];
            png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
            png[8..12].copy_from_slice(&13u32.to_be_bytes());
            png[12..16].copy_from_slice(b"IHDR");
            png[16..20].copy_from_slice(&width.to_be_bytes());
            png[20..24].copy_from_slice(&height.to_be_bytes());
            png
        };
        let info = image_info(&header(640, 480, 24)).unwrap();
        assert_eq!((info.width, info.height, info.byte_len), (640, 480, 24));
        assert_eq!(image_info(&header(0, 10, 24)), None);
        assert_eq!(image_info(&header(MAX_IMAGE_DIMENSION + 1, 1, 24)), None);
        assert_eq!(image_info(&header(4096, 4097, 24)), None);
        assert_eq!(image_info(&header(10, 10, MAX_IMAGE_BYTES + 1)), None);
        let mut bad_signature = header(10, 10, 24);
        bad_signature[1] = b'X';
        assert_eq!(image_info(&bad_signature), None);
        let mut bad_chunk = header(10, 10, 24);
        bad_chunk[12..16].copy_from_slice(b"IDAT");
        assert_eq!(image_info(&bad_chunk), None);
        assert_eq!(image_info(&[0u8; 23]), None);
    }

    #[test]
    fn image_capture_requires_enabled_unpaused_valid_png() {
        let mut png = vec![0u8; 24];
        png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        png[12..16].copy_from_slice(b"IHDR");
        png[16..20].copy_from_slice(&32u32.to_be_bytes());
        png[20..24].copy_from_slice(&16u32.to_be_bytes());
        assert!(should_capture_image(true, false, &png));
        assert!(!should_capture_image(false, false, &png));
        assert!(!should_capture_image(true, true, &png));
        assert!(!should_capture_image(true, false, b"not a png"));
    }

    #[test]
    fn capture_limit_counts_utf8_bytes_not_characters() {
        let text = "é".repeat(MAX_ENTRY_BYTES / 2);
        assert_eq!(text.len(), MAX_ENTRY_BYTES);
        assert!(should_capture(true, false, &text));
        assert!(!should_capture(true, false, &(text + "é")));
    }

    #[test]
    fn edit_text_requires_nonempty_text_within_the_entry_byte_limit() {
        assert_eq!(validate_edit_text(""), Err(EditTextError::Empty));
        assert_eq!(validate_edit_text("text"), Ok(()));
        assert_eq!(validate_edit_text(&"x".repeat(MAX_ENTRY_BYTES)), Ok(()));
        assert_eq!(
            validate_edit_text(&"x".repeat(MAX_ENTRY_BYTES + 1)),
            Err(EditTextError::TooLarge)
        );
    }

    #[test]
    fn search_is_unicode_case_insensitive_and_empty_query_matches_all() {
        assert!(matches_query("Über Café", "ÜBER"));
        assert!(matches_query("Straße", "STRAẞE"));
        assert!(matches_query("anything", ""));
        assert!(!matches_query("anything", "missing"));
    }

    #[test]
    fn expiration_cutoff_uses_the_given_window_with_saturating_arithmetic() {
        let now = 2_000_000_000;
        assert_eq!(
            expiration_cutoff(now, HISTORY_RETENTION_SECONDS),
            now - HISTORY_RETENTION_SECONDS
        );
        assert_eq!(
            expiration_cutoff(i64::MIN, HISTORY_RETENTION_SECONDS),
            i64::MIN
        );
    }

    #[test]
    fn labels_and_monospace_flags_match_the_preview_contract() {
        assert_eq!(ContentKind::Json.label(), "JSON");
        assert_eq!(ContentKind::Xml.label(), "XML/HTML");
        assert_eq!(ContentKind::Code.label(), "Codice");
        assert_eq!(ContentKind::Link.label(), "Link");
        assert_eq!(ContentKind::Email.label(), "Email");
        assert_eq!(ContentKind::PlainText.label(), "Testo");
        assert!(ContentKind::Json.is_monospace());
        assert!(ContentKind::Xml.is_monospace());
        assert!(ContentKind::Code.is_monospace());
        assert!(!ContentKind::Link.is_monospace());
        assert!(!ContentKind::Email.is_monospace());
        assert!(!ContentKind::PlainText.is_monospace());
        for kind in [
            ContentKind::Json,
            ContentKind::Xml,
            ContentKind::Code,
            ContentKind::Link,
            ContentKind::Email,
            ContentKind::PlainText,
        ] {
            assert_eq!(
                ContentKind::from_storage_key(kind.storage_key()),
                Some(kind)
            );
        }
        assert_eq!(ContentKind::from_storage_key("unknown"), None);
    }

    #[test]
    fn detects_valid_json_objects_and_arrays_only() {
        assert_eq!(detect_kind("{\n  \"capture\": true\n}"), ContentKind::Json);
        assert_eq!(detect_kind("[1, 2, 3]"), ContentKind::Json);
        assert_eq!(
            detect_kind("{\"email\": \"person@example.com\"}"),
            ContentKind::Json
        );
        assert_eq!(detect_kind("{nope}"), ContentKind::PlainText);
        assert_eq!(detect_kind("\"hello\""), ContentKind::PlainText);
        assert_eq!(detect_kind("123"), ContentKind::PlainText);
        let oversized = format!("{{{}}}", " ".repeat(JSON_SHAPE_LIMIT));
        assert_eq!(detect_kind(&oversized), ContentKind::Json);
    }

    #[test]
    fn detects_xml_html_and_rejects_comparisons() {
        assert_eq!(
            detect_kind("<profile name=\"Blocco note\">\n  <shortcut/>\n</profile>"),
            ContentKind::Xml
        );
        assert_eq!(
            detect_kind("<!DOCTYPE html><html></html>"),
            ContentKind::Xml
        );
        assert_eq!(detect_kind("<?xml version=\"1.0\"?>"), ContentKind::Xml);
        assert_eq!(detect_kind("</root>"), ContentKind::Xml);
        assert_eq!(detect_kind("< 3 >"), ContentKind::PlainText);
        assert_eq!(detect_kind("<a <b>>"), ContentKind::PlainText);
        assert_eq!(detect_kind("<root"), ContentKind::PlainText);
        assert_eq!(detect_kind("</root foo>"), ContentKind::PlainText);
    }

    #[test]
    fn detects_links_and_single_address_emails() {
        assert_eq!(detect_kind("https://example.com"), ContentKind::Link);
        assert_eq!(detect_kind("HTTPS://EXAMPLE.COM"), ContentKind::Link);
        assert_eq!(
            detect_kind("https://example.com with space"),
            ContentKind::PlainText
        );
        assert_eq!(detect_kind("person@example.com"), ContentKind::Email);
        assert_eq!(
            detect_kind("contact person@example.com"),
            ContentKind::PlainText
        );
        assert_eq!(detect_kind("person@example"), ContentKind::PlainText);
        assert_eq!(detect_kind("@example.com"), ContentKind::PlainText);
    }

    #[test]
    fn detects_code_without_misclassifying_commands_or_prose() {
        assert_eq!(
            detect_kind("fn main() {\n    println!(\"hi\");\n}"),
            ContentKind::Code
        );
        assert_eq!(
            detect_kind("const add = (a, b) => a + b;"),
            ContentKind::Code
        );
        assert_eq!(
            detect_kind("SELECT id, text\nFROM clipboard_entries\nWHERE pinned = 1;"),
            ContentKind::Code
        );
        assert_eq!(
            detect_kind("int main() {\n    return 0;\n}"),
            ContentKind::Code
        );
        assert_eq!(detect_kind("cargo test --locked"), ContentKind::PlainText);
        assert_eq!(
            detect_kind("Via Roma 12, 20121 Milano"),
            ContentKind::PlainText
        );
        assert_eq!(
            detect_kind("ShortcutBuddy è un promemoria di scorciatoie."),
            ContentKind::PlainText
        );
        assert_eq!(detect_kind(" \n\t "), ContentKind::PlainText);
    }
}
