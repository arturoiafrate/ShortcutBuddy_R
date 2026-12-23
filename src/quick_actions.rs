use crate::clipboard::ContentKind;

pub(crate) const MAX_INPUT_BYTES: usize = 1024 * 1024;
const MAX_OUTPUT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    OpenLink,
    ComposeEmail,
    FormatJson,
    FormatXml,
    TidyCode,
}

impl Action {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::OpenLink => crate::lang::t("Apri nel browser"),
            Self::ComposeEmail => crate::lang::t("Scrivi email"),
            Self::FormatJson => crate::lang::t("Formatta JSON"),
            Self::FormatXml => crate::lang::t("Formatta XML/HTML"),
            Self::TidyCode => crate::lang::t("Pulisci codice"),
        }
    }
}

pub(crate) const fn primary_for(kind: ContentKind) -> Option<Action> {
    match kind {
        ContentKind::Link => Some(Action::OpenLink),
        ContentKind::Email => Some(Action::ComposeEmail),
        ContentKind::Json => Some(Action::FormatJson),
        ContentKind::Xml => Some(Action::FormatXml),
        ContentKind::Code => Some(Action::TidyCode),
        ContentKind::PlainText => None,
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Outcome {
    ExternalUri(String),
    Copied(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Error {
    InvalidContent,
    TooLarge,
}

pub(crate) fn apply(action: Action, text: &str) -> Result<Outcome, Error> {
    if text.len() > MAX_INPUT_BYTES {
        return Err(Error::TooLarge);
    }
    match action {
        Action::OpenLink => link_uri(text).map(Outcome::ExternalUri),
        Action::ComposeEmail => email_uri(text).map(Outcome::ExternalUri),
        Action::FormatJson => format_json(text).map(Outcome::Copied),
        Action::FormatXml => format_xml(text).map(Outcome::Copied),
        Action::TidyCode => tidy_code(text).map(Outcome::Copied),
    }
}

fn link_uri(text: &str) -> Result<String, Error> {
    let trimmed = text.trim();
    let is_http = starts_with_ignore_ascii_case(trimmed, "http://")
        || starts_with_ignore_ascii_case(trimmed, "https://");
    if !is_http
        || trimmed
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(Error::InvalidContent);
    }
    Ok(trimmed.to_owned())
}

fn email_uri(text: &str) -> Result<String, Error> {
    let address = text.trim();
    if address.is_empty()
        || address
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(Error::InvalidContent);
    }
    let mut parts = address.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(Error::InvalidContent);
    };
    let Some((host, tld)) = domain.rsplit_once('.') else {
        return Err(Error::InvalidContent);
    };
    if local.is_empty() || host.is_empty() || tld.is_empty() {
        return Err(Error::InvalidContent);
    }
    let mut encoded = String::with_capacity(address.len() + "mailto:".len());
    encoded.push_str("mailto:");
    for byte in address.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'@') {
            encoded.push(char::from(byte));
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    Ok(encoded)
}

fn starts_with_ignore_ascii_case(text: &str, prefix: &str) -> bool {
    text.len() >= prefix.len()
        && text.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

fn push_checked(out: &mut String, piece: &str) -> Result<(), Error> {
    if out.len().saturating_add(piece.len()) > MAX_OUTPUT_BYTES {
        return Err(Error::TooLarge);
    }
    out.push_str(piece);
    Ok(())
}

fn push_indent(out: &mut String, depth: usize) -> Result<(), Error> {
    let mut spaces = depth.checked_mul(2).ok_or(Error::TooLarge)?;
    if out.len().saturating_add(spaces) > MAX_OUTPUT_BYTES {
        return Err(Error::TooLarge);
    }
    const CHUNK: &str = "                                                                ";
    while spaces >= CHUNK.len() {
        out.push_str(CHUNK);
        spaces -= CHUNK.len();
    }
    out.push_str(&CHUNK[..spaces]);
    Ok(())
}

fn push_newline_indent(out: &mut String, depth: usize) -> Result<(), Error> {
    push_checked(out, "\n")?;
    push_indent(out, depth)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum JsonObjectState {
    Start,
    Key,
    Colon,
    Value,
    AfterValue,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum JsonArrayState {
    Start,
    Comma,
    AfterValue,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum JsonFrame {
    Object(JsonObjectState),
    Array(JsonArrayState),
}

fn format_json(text: &str) -> Result<String, Error> {
    let source = text.trim();
    let bytes = source.as_bytes();
    if bytes.is_empty() {
        return Err(Error::InvalidContent);
    }
    let mut out = String::with_capacity(bytes.len());
    let mut stack: Vec<JsonFrame> = Vec::new();
    let mut root_done = false;
    let mut index = 0;
    while index < bytes.len() {
        if matches!(bytes[index], b' ' | b'\t' | b'\n' | b'\r') {
            index += 1;
            continue;
        }
        let Some(frame) = stack.last().copied() else {
            if root_done {
                return Err(Error::InvalidContent);
            }
            index = json_value(source, index, &mut out, &mut stack, &mut root_done)?;
            continue;
        };
        match frame {
            JsonFrame::Object(state) => match state {
                JsonObjectState::Start | JsonObjectState::Key => {
                    if state == JsonObjectState::Start && bytes[index] == b'}' {
                        push_checked(&mut out, "}")?;
                        stack.pop();
                        json_complete_value(&mut stack, &mut root_done)?;
                        index += 1;
                    } else {
                        if bytes[index] != b'"' {
                            return Err(Error::InvalidContent);
                        }
                        let end = json_string_end(bytes, index)?;
                        push_newline_indent(&mut out, stack.len())?;
                        push_checked(&mut out, &source[index..end])?;
                        if let Some(JsonFrame::Object(state)) = stack.last_mut() {
                            *state = JsonObjectState::Colon;
                        }
                        index = end;
                    }
                }
                JsonObjectState::Colon => {
                    if bytes[index] != b':' {
                        return Err(Error::InvalidContent);
                    }
                    push_checked(&mut out, ": ")?;
                    if let Some(JsonFrame::Object(state)) = stack.last_mut() {
                        *state = JsonObjectState::Value;
                    }
                    index += 1;
                }
                JsonObjectState::Value => {
                    index = json_value(source, index, &mut out, &mut stack, &mut root_done)?;
                }
                JsonObjectState::AfterValue => match bytes[index] {
                    b',' => {
                        push_checked(&mut out, ",")?;
                        if let Some(JsonFrame::Object(state)) = stack.last_mut() {
                            *state = JsonObjectState::Key;
                        }
                        index += 1;
                    }
                    b'}' => {
                        stack.pop();
                        push_newline_indent(&mut out, stack.len())?;
                        push_checked(&mut out, "}")?;
                        json_complete_value(&mut stack, &mut root_done)?;
                        index += 1;
                    }
                    _ => return Err(Error::InvalidContent),
                },
            },
            JsonFrame::Array(state) => match state {
                JsonArrayState::Start | JsonArrayState::Comma => {
                    if state == JsonArrayState::Start && bytes[index] == b']' {
                        push_checked(&mut out, "]")?;
                        stack.pop();
                        json_complete_value(&mut stack, &mut root_done)?;
                        index += 1;
                    } else {
                        index = json_value(source, index, &mut out, &mut stack, &mut root_done)?;
                    }
                }
                JsonArrayState::AfterValue => match bytes[index] {
                    b',' => {
                        push_checked(&mut out, ",")?;
                        if let Some(JsonFrame::Array(state)) = stack.last_mut() {
                            *state = JsonArrayState::Comma;
                        }
                        index += 1;
                    }
                    b']' => {
                        stack.pop();
                        push_newline_indent(&mut out, stack.len())?;
                        push_checked(&mut out, "]")?;
                        json_complete_value(&mut stack, &mut root_done)?;
                        index += 1;
                    }
                    _ => return Err(Error::InvalidContent),
                },
            },
        }
    }
    if root_done && stack.is_empty() {
        Ok(out)
    } else {
        Err(Error::InvalidContent)
    }
}

fn json_value(
    source: &str,
    index: usize,
    out: &mut String,
    stack: &mut Vec<JsonFrame>,
    root_done: &mut bool,
) -> Result<usize, Error> {
    let bytes = source.as_bytes();
    if matches!(
        stack.last(),
        Some(JsonFrame::Array(
            JsonArrayState::Start | JsonArrayState::Comma
        ))
    ) {
        push_newline_indent(out, stack.len())?;
    }
    match bytes[index] {
        b'{' => {
            push_checked(out, "{")?;
            stack.push(JsonFrame::Object(JsonObjectState::Start));
            Ok(index + 1)
        }
        b'[' => {
            push_checked(out, "[")?;
            stack.push(JsonFrame::Array(JsonArrayState::Start));
            Ok(index + 1)
        }
        b'"' => {
            let end = json_string_end(bytes, index)?;
            push_checked(out, &source[index..end])?;
            json_complete_value(stack, root_done)?;
            Ok(end)
        }
        b't' => {
            json_literal(bytes, index, "true", out)?;
            json_complete_value(stack, root_done)?;
            Ok(index + 4)
        }
        b'f' => {
            json_literal(bytes, index, "false", out)?;
            json_complete_value(stack, root_done)?;
            Ok(index + 5)
        }
        b'n' => {
            json_literal(bytes, index, "null", out)?;
            json_complete_value(stack, root_done)?;
            Ok(index + 4)
        }
        b'-' | b'0'..=b'9' => {
            let end = json_number_end(bytes, index)?;
            push_checked(out, &source[index..end])?;
            json_complete_value(stack, root_done)?;
            Ok(end)
        }
        _ => Err(Error::InvalidContent),
    }
}

fn json_literal(bytes: &[u8], index: usize, literal: &str, out: &mut String) -> Result<(), Error> {
    if bytes.get(index..index + literal.len()) != Some(literal.as_bytes()) {
        return Err(Error::InvalidContent);
    }
    push_checked(out, literal)
}

fn json_complete_value(stack: &mut [JsonFrame], root_done: &mut bool) -> Result<(), Error> {
    match stack.last_mut() {
        Some(JsonFrame::Object(state)) if *state == JsonObjectState::Value => {
            *state = JsonObjectState::AfterValue;
            Ok(())
        }
        Some(JsonFrame::Array(state))
            if matches!(*state, JsonArrayState::Start | JsonArrayState::Comma) =>
        {
            *state = JsonArrayState::AfterValue;
            Ok(())
        }
        Some(_) => Err(Error::InvalidContent),
        None => {
            *root_done = true;
            Ok(())
        }
    }
}

fn json_string_end(bytes: &[u8], start: usize) -> Result<usize, Error> {
    let mut index = start + 1;
    while index < bytes.len() {
        match bytes[index] {
            b'"' => return Ok(index + 1),
            b'\\' => {
                index += 1;
                let Some(&escape) = bytes.get(index) else {
                    return Err(Error::InvalidContent);
                };
                match escape {
                    b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => index += 1,
                    b'u' => {
                        let Some(hex) = bytes.get(index + 1..index + 5) else {
                            return Err(Error::InvalidContent);
                        };
                        if !hex.iter().all(|byte| byte.is_ascii_hexdigit()) {
                            return Err(Error::InvalidContent);
                        }
                        index += 5;
                    }
                    _ => return Err(Error::InvalidContent),
                }
            }
            0x00..=0x1f => return Err(Error::InvalidContent),
            _ => index += 1,
        }
    }
    Err(Error::InvalidContent)
}

fn json_number_end(bytes: &[u8], start: usize) -> Result<usize, Error> {
    let mut index = start;
    if bytes[index] == b'-' {
        index += 1;
        if index >= bytes.len() {
            return Err(Error::InvalidContent);
        }
    }
    match bytes.get(index) {
        Some(b'0') => index += 1,
        Some(b'1'..=b'9') => {
            index += 1;
            while bytes.get(index).is_some_and(u8::is_ascii_digit) {
                index += 1;
            }
        }
        _ => return Err(Error::InvalidContent),
    }
    if bytes.get(index) == Some(&b'.') {
        index += 1;
        if !bytes.get(index).is_some_and(u8::is_ascii_digit) {
            return Err(Error::InvalidContent);
        }
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
    }
    if matches!(bytes.get(index), Some(b'e' | b'E')) {
        index += 1;
        if matches!(bytes.get(index), Some(b'+' | b'-')) {
            index += 1;
        }
        if !bytes.get(index).is_some_and(u8::is_ascii_digit) {
            return Err(Error::InvalidContent);
        }
        while bytes.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
    }
    Ok(index)
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum PrevXml {
    Text,
    Open(String),
    Structural,
}

#[derive(Clone, Debug)]
struct XmlFrame {
    name: String,
    mixed: bool,
}

fn format_xml(text: &str) -> Result<String, Error> {
    let source = text.trim();
    let bytes = source.as_bytes();
    if bytes.is_empty() || bytes[0] != b'<' {
        return Err(Error::InvalidContent);
    }
    let mut out = String::with_capacity(bytes.len());
    let mut stack: Vec<XmlFrame> = Vec::new();
    let mut prev: Option<PrevXml> = None;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'<' {
            let end = source[index..]
                .find('<')
                .map_or(bytes.len(), |offset| index + offset);
            let chunk = &source[index..end];
            push_checked(&mut out, chunk)?;
            if chunk.chars().any(|character| !character.is_whitespace())
                && let Some(frame) = stack.last_mut()
            {
                frame.mixed = true;
            }
            prev = Some(PrevXml::Text);
            index = end;
            continue;
        }
        if source[index..].starts_with("<!--") {
            let Some(offset) = source[index + 4..].find("-->") else {
                return Err(Error::InvalidContent);
            };
            let end = index + 4 + offset + 3;
            xml_emit_structural(&mut out, &stack, &mut prev, source, index, end)?;
            index = end;
            continue;
        }
        if source[index..].starts_with("<![CDATA[") {
            let Some(offset) = source[index + 9..].find("]]>") else {
                return Err(Error::InvalidContent);
            };
            let end = index + 9 + offset + 3;
            push_checked(&mut out, &source[index..end])?;
            if let Some(frame) = stack.last_mut() {
                frame.mixed = true;
            }
            prev = Some(PrevXml::Text);
            index = end;
            continue;
        }
        if source[index..].starts_with("<?") {
            let Some(offset) = source[index + 2..].find("?>") else {
                return Err(Error::InvalidContent);
            };
            let end = index + 2 + offset + 2;
            xml_emit_structural(&mut out, &stack, &mut prev, source, index, end)?;
            index = end;
            continue;
        }
        if source[index..].starts_with("<!") {
            let end = xml_doctype_end(bytes, index)?;
            xml_emit_structural(&mut out, &stack, &mut prev, source, index, end)?;
            index = end;
            continue;
        }
        if source[index..].starts_with("</") {
            let end = xml_tag_end(bytes, index)?;
            let name = xml_closing_name(&source[index..end])?.to_owned();
            let Some(frame) = stack.last() else {
                return Err(Error::InvalidContent);
            };
            if !frame.name.eq_ignore_ascii_case(&name) {
                return Err(Error::InvalidContent);
            }
            let closing_mixed = frame.mixed;
            stack.pop();
            let mixed = closing_mixed || stack.iter().any(|frame| frame.mixed);
            let empty_pair = matches!(
                prev.as_ref(),
                Some(PrevXml::Open(previous)) if previous.eq_ignore_ascii_case(&name)
            );
            let adjacent = matches!(prev, Some(PrevXml::Open(_) | PrevXml::Structural));
            if adjacent && !empty_pair && !mixed {
                push_newline_indent(&mut out, stack.len())?;
            }
            push_checked(&mut out, &source[index..end])?;
            prev = Some(PrevXml::Structural);
            index = end;
            continue;
        }
        let end = xml_tag_end(bytes, index)?;
        let tag = &source[index..end];
        let name = xml_name(tag, 1)?;
        let self_closing = tag[..tag.len() - 1].trim_end().ends_with('/');
        let raw_element = !self_closing
            && ["pre", "textarea", "script", "style"]
                .iter()
                .any(|raw| name.eq_ignore_ascii_case(raw));
        if raw_element {
            let block_end = xml_raw_block_end(source, end, name)?;
            xml_emit_structural(&mut out, &stack, &mut prev, source, index, block_end)?;
            index = block_end;
            continue;
        }
        let void_html = xml_is_void_html(name);
        if self_closing || void_html {
            xml_emit_structural(&mut out, &stack, &mut prev, source, index, end)?;
            index = end;
            continue;
        }
        let mixed = stack.iter().any(|frame| frame.mixed);
        let adjacent = matches!(prev, Some(PrevXml::Open(_) | PrevXml::Structural));
        if adjacent && !mixed {
            push_newline_indent(&mut out, stack.len())?;
        }
        push_checked(&mut out, tag)?;
        stack.push(XmlFrame {
            name: name.to_owned(),
            mixed: false,
        });
        prev = Some(PrevXml::Open(name.to_owned()));
        index = end;
    }
    if stack.is_empty() {
        Ok(out)
    } else {
        Err(Error::InvalidContent)
    }
}

fn xml_emit_structural(
    out: &mut String,
    stack: &[XmlFrame],
    prev: &mut Option<PrevXml>,
    source: &str,
    start: usize,
    end: usize,
) -> Result<(), Error> {
    let mixed = stack.iter().any(|frame| frame.mixed);
    let adjacent = matches!(prev, Some(PrevXml::Open(_) | PrevXml::Structural));
    if adjacent && !mixed {
        push_newline_indent(out, stack.len())?;
    }
    push_checked(out, &source[start..end])?;
    *prev = Some(PrevXml::Structural);
    Ok(())
}

fn xml_tag_end(bytes: &[u8], start: usize) -> Result<usize, Error> {
    let mut quote = 0u8;
    let mut index = start + 1;
    while index < bytes.len() {
        let byte = bytes[index];
        if quote != 0 {
            if byte == quote {
                quote = 0;
            }
        } else if byte == b'"' || byte == b'\'' {
            quote = byte;
        } else if byte == b'>' {
            return Ok(index + 1);
        }
        index += 1;
    }
    Err(Error::InvalidContent)
}

fn xml_doctype_end(bytes: &[u8], start: usize) -> Result<usize, Error> {
    let mut quote = 0u8;
    let mut brackets = 0usize;
    let mut index = start + 1;
    while index < bytes.len() {
        let byte = bytes[index];
        if quote != 0 {
            if byte == quote {
                quote = 0;
            }
        } else {
            match byte {
                b'"' | b'\'' => quote = byte,
                b'[' => brackets += 1,
                b']' => brackets = brackets.saturating_sub(1),
                b'>' if brackets == 0 => return Ok(index + 1),
                _ => {}
            }
        }
        index += 1;
    }
    Err(Error::InvalidContent)
}

fn xml_name(tag: &str, start: usize) -> Result<&str, Error> {
    let bytes = tag.as_bytes();
    let mut index = start;
    let begin = index;
    while index < bytes.len()
        && (bytes[index].is_ascii_alphanumeric()
            || matches!(bytes[index], b'_' | b':' | b'-' | b'.')
            || bytes[index] >= 0x80)
    {
        index += 1;
    }
    if index == begin {
        Err(Error::InvalidContent)
    } else {
        Ok(&tag[begin..index])
    }
}

fn xml_closing_name(tag: &str) -> Result<&str, Error> {
    let name = xml_name(tag, 2)?;
    let rest_start = 2 + name.len();
    if tag[rest_start..tag.len() - 1]
        .chars()
        .any(|character| !character.is_whitespace())
    {
        return Err(Error::InvalidContent);
    }
    Ok(name)
}

fn xml_raw_block_end(source: &str, from: usize, name: &str) -> Result<usize, Error> {
    let bytes = source.as_bytes();
    let mut search = from;
    while let Some(offset) = source[search..].find("</") {
        let tag_start = search + offset;
        let after = tag_start + 2;
        if bytes.len() >= after + name.len()
            && bytes[after..after + name.len()].eq_ignore_ascii_case(name.as_bytes())
        {
            let next = after + name.len();
            if next < bytes.len() && (bytes[next].is_ascii_whitespace() || bytes[next] == b'>') {
                return xml_tag_end(bytes, tag_start);
            }
        }
        search = tag_start + 2;
    }
    Err(Error::InvalidContent)
}

fn xml_is_void_html(name: &str) -> bool {
    [
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
        "source", "track", "wbr",
    ]
    .iter()
    .any(|void| name.eq_ignore_ascii_case(void))
}

fn tidy_code(text: &str) -> Result<String, Error> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len());
    for segment in normalized.split_inclusive('\n') {
        let (line, newline) = match segment.strip_suffix('\n') {
            Some(line) => (line, true),
            None => (segment, false),
        };
        push_checked(&mut out, line.trim_end_matches([' ', '\t']))?;
        if newline {
            push_checked(&mut out, "\n")?;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_actions_follow_content_kind() {
        assert_eq!(primary_for(ContentKind::Link), Some(Action::OpenLink));
        assert_eq!(primary_for(ContentKind::Email), Some(Action::ComposeEmail));
        assert_eq!(primary_for(ContentKind::Json), Some(Action::FormatJson));
        assert_eq!(primary_for(ContentKind::Xml), Some(Action::FormatXml));
        assert_eq!(primary_for(ContentKind::Code), Some(Action::TidyCode));
        assert_eq!(primary_for(ContentKind::PlainText), None);
        assert_eq!(Action::OpenLink.label(), crate::lang::t("Apri nel browser"));
        assert_eq!(Action::ComposeEmail.label(), crate::lang::t("Scrivi email"));
        assert_eq!(Action::FormatJson.label(), crate::lang::t("Formatta JSON"));
        assert_eq!(
            Action::FormatXml.label(),
            crate::lang::t("Formatta XML/HTML")
        );
        assert_eq!(Action::TidyCode.label(), crate::lang::t("Pulisci codice"));
    }

    #[test]
    fn links_allow_only_http_https_without_whitespace_or_controls() {
        let uri = apply(Action::OpenLink, "  HTTPS://example.com/a?b=1#c \n").unwrap();
        assert_eq!(
            uri,
            Outcome::ExternalUri("HTTPS://example.com/a?b=1#c".into())
        );
        assert_eq!(
            apply(Action::OpenLink, "https://example.com with space"),
            Err(Error::InvalidContent)
        );
        assert_eq!(
            apply(Action::OpenLink, "mailto:person@example.com"),
            Err(Error::InvalidContent)
        );
        assert_eq!(
            apply(Action::OpenLink, "https://example.com/\u{0007}"),
            Err(Error::InvalidContent)
        );
        assert_eq!(
            apply(Action::OpenLink, "javascript:alert(1)"),
            Err(Error::InvalidContent)
        );
    }

    #[test]
    fn emails_become_encoded_mailto_uris() {
        assert_eq!(
            apply(Action::ComposeEmail, "  nome.cognome@example.com \n").unwrap(),
            Outcome::ExternalUri("mailto:nome.cognome@example.com".into())
        );
        assert_eq!(
            apply(Action::ComposeEmail, "a+b@café.example").unwrap(),
            Outcome::ExternalUri("mailto:a%2Bb@caf%C3%A9.example".into())
        );
        for invalid in [
            "",
            "person",
            "person@example",
            "@example.com",
            "a@b@example.com",
            "a b@example.com",
            "a\u{0000}@example.com",
        ] {
            assert_eq!(
                apply(Action::ComposeEmail, invalid),
                Err(Error::InvalidContent),
                "{invalid:?}"
            );
        }
    }

    #[test]
    fn json_formatting_preserves_tokens_order_numbers_and_strings() {
        let source = r#"{"z":1,"a":{"b":[1,true,null,{},[]],"s":"a { b } : c , \"quoted\" \\","n":123456789012345678901234567890,"f":-1.5e+3}}"#;
        let expected = "{\n  \"z\": 1,\n  \"a\": {\n    \"b\": [\n      1,\n      true,\n      null,\n      {},\n      []\n    ],\n    \"s\": \"a { b } : c , \\\"quoted\\\" \\\\\",\n    \"n\": 123456789012345678901234567890,\n    \"f\": -1.5e+3\n  }\n}";
        let formatted = apply(Action::FormatJson, source).unwrap();
        assert_eq!(formatted, Outcome::Copied(expected.into()));
        let again = apply(Action::FormatJson, expected).unwrap();
        assert_eq!(again, formatted);
    }

    #[test]
    fn json_formatting_accepts_top_level_scalars_and_rejects_invalid_documents() {
        assert_eq!(
            apply(Action::FormatJson, "  -0.5E-2  ").unwrap(),
            Outcome::Copied("-0.5E-2".into())
        );
        assert_eq!(
            apply(Action::FormatJson, "\"a\\u00e9b\"").unwrap(),
            Outcome::Copied("\"a\\u00e9b\"".into())
        );
        for invalid in [
            "",
            "   ",
            "{nope}",
            "{\"a\":1,}",
            "[1,]",
            "{\"a\" 1}",
            "{\"a\":}",
            "{\"a\":01}",
            "{\"a\":1.}",
            "{\"a\":1e}",
            "{\"a\":+1}",
            "{\"a\":\"raw\nnewline\"}",
            "{\"a\":\"bad\\x\"}",
            "{\"a\":\"\\u12\"}",
            "{\"a\":\"unterminated}",
            "{\"a\":1} trailing",
            "{",
            "[",
        ] {
            assert_eq!(
                apply(Action::FormatJson, invalid),
                Err(Error::InvalidContent),
                "{invalid:?}"
            );
        }
    }

    #[test]
    fn json_formatting_stops_when_output_limit_is_reached() {
        let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
        assert_eq!(apply(Action::FormatJson, &deep), Err(Error::TooLarge));
        let oversized = "{} ".repeat(MAX_INPUT_BYTES / 3 + 1);
        assert_eq!(apply(Action::FormatJson, &oversized), Err(Error::TooLarge));
    }

    #[test]
    fn xml_formatting_indents_structural_tags_and_preserves_text() {
        let source = "<root><item id=\"1\">Testo <b>grassetto</b></item><empty/><br><p><b>x</b><i>y</i></p></root>";
        let expected = "<root>\n  <item id=\"1\">Testo <b>grassetto</b></item>\n  <empty/>\n  <br>\n  <p>\n    <b>x</b>\n    <i>y</i>\n  </p>\n</root>";
        let formatted = apply(Action::FormatXml, source).unwrap();
        assert_eq!(formatted, Outcome::Copied(expected.into()));
        assert_eq!(apply(Action::FormatXml, expected).unwrap(), formatted);
    }

    #[test]
    fn xml_formatting_keeps_special_blocks_and_existing_whitespace() {
        let source = "<?xml version=\"1.0\"?><root><!-- c --><pre>  a\n <b>b</b>\n</pre><script>if (a < b) {}</script><textarea> x </textarea><![CDATA[<raw>]]><item>  spaced  </item></root>";
        let formatted = apply(Action::FormatXml, source).unwrap();
        let Outcome::Copied(output) = formatted else {
            panic!("expected copied output");
        };
        assert!(output.contains("<!-- c -->"));
        assert!(output.contains("<pre>  a\n <b>b</b>\n</pre>"));
        assert!(output.contains("<script>if (a < b) {}</script>"));
        assert!(output.contains("<textarea> x </textarea>"));
        assert!(output.contains("<![CDATA[<raw>]]>"));
        assert!(output.contains("<item>  spaced  </item>"));
        assert!(!output.contains("\n    <!-- c -->"));
    }

    #[test]
    fn xml_formatting_rejects_malformed_documents() {
        for invalid in [
            "",
            "text only",
            "<root>",
            "<root><a></root>",
            "<root></a></root>",
            "<root><a/>",
            "<root></root extra",
            "<root attr=\"unterminated></root>",
            "<root><!-- unclosed</root>",
            "<root><![CDATA[unclosed</root>",
            "<root><?xml unclosed</root>",
            "<root><pre>unclosed</root>",
            "<root><br></br></root>",
        ] {
            assert_eq!(
                apply(Action::FormatXml, invalid),
                Err(Error::InvalidContent),
                "{invalid:?}"
            );
        }
    }

    #[test]
    fn xml_formatting_stops_when_output_limit_is_reached() {
        let depth = 2_000;
        let deep = format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
        assert_eq!(apply(Action::FormatXml, &deep), Err(Error::TooLarge));
    }

    #[test]
    fn code_tidy_normalizes_line_endings_and_trailing_horizontal_whitespace() {
        let source = "fn main() {  \r\n\tlet x = 1; \t\r\n\r\n  keep  internal  \n}";
        let expected = "fn main() {\n\tlet x = 1;\n\n  keep  internal\n}";
        let tidied = apply(Action::TidyCode, source).unwrap();
        assert_eq!(tidied, Outcome::Copied(expected.into()));
        assert_eq!(apply(Action::TidyCode, expected).unwrap(), tidied);
        assert_eq!(
            apply(Action::TidyCode, "a  \n").unwrap(),
            Outcome::Copied("a\n".into())
        );
        assert_eq!(
            apply(Action::TidyCode, "a  ").unwrap(),
            Outcome::Copied("a".into())
        );
        assert_eq!(
            apply(Action::TidyCode, "   \t").unwrap(),
            Outcome::Copied(String::new())
        );
    }

    #[test]
    fn oversized_inputs_are_rejected_before_formatting() {
        let oversized = "x".repeat(MAX_INPUT_BYTES + 1);
        for action in [
            Action::OpenLink,
            Action::ComposeEmail,
            Action::FormatJson,
            Action::FormatXml,
            Action::TidyCode,
        ] {
            assert_eq!(
                apply(action, &oversized),
                Err(Error::TooLarge),
                "{action:?}"
            );
        }
    }
}
