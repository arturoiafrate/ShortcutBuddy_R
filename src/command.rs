pub(crate) fn parse_command<'a>(query: &'a str, prefix: &str) -> Option<&'a str> {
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
    Some(rest.trim())
}
