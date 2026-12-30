#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Layers {
    pub(crate) keyword: String,
    pub(crate) string: String,
    pub(crate) comment: String,
    pub(crate) number: String,
}

const JS_KEYWORDS: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "from",
    "function",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "null",
    "of",
    "return",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "with",
    "yield",
];

const PS_KEYWORDS: &[&str] = &[
    "begin",
    "break",
    "catch",
    "class",
    "continue",
    "data",
    "define",
    "do",
    "dynamicparam",
    "else",
    "elseif",
    "end",
    "enum",
    "exit",
    "false",
    "filter",
    "finally",
    "for",
    "foreach",
    "from",
    "function",
    "hidden",
    "if",
    "in",
    "inlinescript",
    "namespace",
    "null",
    "parallel",
    "param",
    "process",
    "return",
    "sequence",
    "static",
    "switch",
    "throw",
    "trap",
    "true",
    "try",
    "until",
    "using",
    "var",
    "while",
    "workflow",
];

fn is_keyword(word: &str, language: i32) -> bool {
    if language == 1 {
        let lower = word.to_ascii_lowercase();
        PS_KEYWORDS.contains(&lower.as_str())
    } else {
        JS_KEYWORDS.contains(&word)
    }
}

fn mask(chars: &[char]) -> Vec<char> {
    chars
        .iter()
        .map(|c| if c.is_whitespace() { *c } else { ' ' })
        .collect()
}

fn copy(chars: &[char], target: &mut [char], start: usize, end: usize) {
    target[start..end].copy_from_slice(&chars[start..end]);
}

pub(crate) fn highlight(source: &str, language: i32) -> Layers {
    let chars: Vec<char> = source.chars().collect();
    let n = chars.len();
    let mut keyword = mask(&chars);
    let mut string = mask(&chars);
    let mut comment = mask(&chars);
    let mut number = mask(&chars);
    let powershell = language == 1;
    let mut i = 0;

    while i < n {
        let c = chars[i];
        let next = chars.get(i + 1).copied();

        if powershell && c == '#' {
            let end = line_end(&chars, i);
            copy(&chars, &mut comment, i, end);
            i = end;
            continue;
        }
        if powershell && c == '<' && next == Some('#') {
            let end = find_pair(&chars, i + 2, '#', '>').unwrap_or(n);
            copy(&chars, &mut comment, i, end);
            i = end;
            continue;
        }
        if !powershell && c == '/' && next == Some('/') {
            let end = line_end(&chars, i);
            copy(&chars, &mut comment, i, end);
            i = end;
            continue;
        }
        if !powershell && c == '/' && next == Some('*') {
            let end = find_pair(&chars, i + 2, '*', '/').unwrap_or(n);
            copy(&chars, &mut comment, i, end);
            i = end;
            continue;
        }
        if c == '"' || c == '\'' || (!powershell && c == '`') {
            let end = string_end(&chars, i, powershell);
            copy(&chars, &mut string, i, end);
            i = end;
            continue;
        }
        if c.is_ascii_digit()
            || (!powershell && c == '.' && next.is_some_and(|n| n.is_ascii_digit()))
        {
            let mut end = i + 1;
            while end < n {
                let ch = chars[end];
                let exponent_sign = (ch == '+' || ch == '-') && matches!(chars[end - 1], 'e' | 'E');
                if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' || exponent_sign {
                    end += 1;
                } else {
                    break;
                }
            }
            copy(&chars, &mut number, i, end);
            i = end;
            continue;
        }
        if c.is_alphabetic() || c == '_' || c == '$' {
            let mut end = i + 1;
            while end < n
                && (chars[end].is_alphanumeric() || chars[end] == '_' || chars[end] == '$')
            {
                end += 1;
            }
            let word: String = chars[i..end].iter().collect();
            if is_keyword(&word, language) {
                copy(&chars, &mut keyword, i, end);
            }
            i = end;
            continue;
        }
        i += 1;
    }

    Layers {
        keyword: keyword.into_iter().collect(),
        string: string.into_iter().collect(),
        comment: comment.into_iter().collect(),
        number: number.into_iter().collect(),
    }
}

fn line_end(chars: &[char], start: usize) -> usize {
    chars[start..]
        .iter()
        .position(|c| *c == '\n')
        .map_or(chars.len(), |offset| start + offset)
}

fn find_pair(chars: &[char], start: usize, first: char, second: char) -> Option<usize> {
    let mut i = start;
    while i + 1 < chars.len() {
        if chars[i] == first && chars[i + 1] == second {
            return Some(i + 2);
        }
        i += 1;
    }
    None
}

fn string_end(chars: &[char], start: usize, powershell: bool) -> usize {
    let quote = chars[start];
    let multiline = powershell || quote == '`';
    let mut i = start + 1;
    while i < chars.len() {
        let c = chars[i];
        if powershell && quote == '"' && c == '`' {
            i += 2;
            continue;
        }
        if !powershell && c == '\\' {
            i += 2;
            continue;
        }
        if c == quote {
            if powershell && quote == '\'' && chars.get(i + 1) == Some(&'\'') {
                i += 2;
                continue;
            }
            return i + 1;
        }
        if c == '\n' && !multiline {
            return i;
        }
        i += 1;
    }
    chars.len()
}

/// Line and visual column of the caret, counting tabs as four spaces.
pub(crate) fn caret_position(source: &str, byte_offset: i32) -> (i32, i32) {
    let offset = (byte_offset.max(0) as usize).min(source.len());
    let mut line = 0;
    let mut column = 0;
    for (index, c) in source.char_indices() {
        if index >= offset {
            break;
        }
        match c {
            '\n' => {
                line += 1;
                column = 0;
            }
            '\t' => column = (column / 4 + 1) * 4,
            '\r' => {}
            _ => column += 1,
        }
    }
    (line, column)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(layer: &str) -> Vec<&str> {
        layer.split('\n').map(str::trim).collect()
    }

    #[test]
    fn javascript_colors_keywords_strings_comments_and_numbers() {
        let source = "const x = \"if // no\"; // let\nreturn 42;";
        let layers = highlight(source, 0);
        assert_eq!(lines(&layers.keyword), ["const", "return"]);
        assert!(!layers.keyword.contains("if // no"));
        assert_eq!(lines(&layers.string), ["\"if // no\"", ""]);
        assert_eq!(lines(&layers.comment), ["// let", ""]);
        assert_eq!(lines(&layers.number), ["", "42"]);
        assert_eq!(layers.keyword.chars().count(), source.chars().count());
    }

    #[test]
    fn powershell_is_case_insensitive_and_skips_hashes_in_strings() {
        let source = "IF ($true) { Write-Host \"# not comment\" } # hidden\n<# block\nreturn #>";
        let layers = highlight(source, 1);
        assert!(lines(&layers.keyword).contains(&"IF"));
        assert!(!layers.comment.contains("# not comment"));
        assert_eq!(
            lines(&layers.comment),
            ["# hidden", "<# block", "return #>"]
        );
        assert_eq!(lines(&layers.string), ["\"# not comment\"", "", ""]);
    }

    #[test]
    fn escaped_quotes_keep_the_string_together() {
        let js = highlight("const a = \"x\\\"if\"; return;", 0);
        assert!(!js.keyword.contains("if"));
        let ps = highlight("$a = 'it''s if'; return", 1);
        assert!(!ps.keyword.contains("if"));
    }

    #[test]
    fn caret_counts_lines_columns_and_tabs() {
        assert_eq!(caret_position("", 0), (0, 0));
        assert_eq!(caret_position("ab\ncd", 4), (1, 1));
        assert_eq!(caret_position("a\tb", 2), (0, 4));
        assert_eq!(caret_position("a\tb", 99), (0, 5));
    }
}
