pub(crate) struct Edit {
    pub(crate) text: String,
    pub(crate) anchor: i32,
    pub(crate) cursor: i32,
}

pub(crate) fn line_numbers(source: &str) -> String {
    use std::fmt::Write as _;
    // shortcut: number the first 10,000 lines; virtualize the gutter for very large scripts.
    let lines = (source.bytes().filter(|byte| *byte == b'\n').count() + 1).min(10_000);
    let width = lines.to_string().len();
    let mut numbers = String::new();
    for line in 1..=lines {
        if line > 1 {
            numbers.push('\n');
        }
        write!(numbers, "{line:>width$}").expect("writing to a String");
    }
    numbers
}

pub(crate) fn indent(source: &str, anchor: i32, cursor: i32, shift: bool, newline: bool) -> Edit {
    let anchor = source.floor_char_boundary((anchor.max(0) as usize).min(source.len()));
    let cursor = source.floor_char_boundary((cursor.max(0) as usize).min(source.len()));
    let (start, end) = if anchor <= cursor {
        (anchor, cursor)
    } else {
        (cursor, anchor)
    };
    let mut text = source.to_owned();

    if newline {
        let line = source[..start].rfind('\n').map_or(0, |index| index + 1);
        let prefix = &source[line..start];
        let whitespace: String = prefix
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let extra = if prefix.trim_end().ends_with('{') {
            "    "
        } else {
            ""
        };
        let insertion = format!("\n{whitespace}{extra}");
        text.replace_range(start..end, &insertion);
        let position = (start + insertion.len()) as i32;
        return Edit {
            text,
            anchor: position,
            cursor: position,
        };
    }

    if start == end && !shift {
        text.insert_str(start, "    ");
        let position = (start + 4) as i32;
        return Edit {
            text,
            anchor: position,
            cursor: position,
        };
    }

    let first = source[..start].rfind('\n').map_or(0, |index| index + 1);
    let mut positions = vec![first];
    while let Some(next) = source[positions[positions.len() - 1]..end]
        .find('\n')
        .map(|index| positions[positions.len() - 1] + index + 1)
    {
        if next >= end {
            break;
        }
        positions.push(next);
    }
    let mut anchor = anchor;
    let mut cursor = cursor;
    for position in positions.into_iter().rev() {
        let removed = if shift {
            if source[position..].starts_with('\t') {
                1
            } else {
                source[position..]
                    .bytes()
                    .take_while(|byte| *byte == b' ')
                    .take(4)
                    .count()
            }
        } else {
            0
        };
        if shift {
            text.replace_range(position..position + removed, "");
        } else {
            text.insert_str(position, "    ");
        }
        for offset in [&mut anchor, &mut cursor] {
            if shift {
                *offset -= removed.min(offset.saturating_sub(position));
            } else if *offset >= position {
                *offset += 4;
            }
        }
    }
    Edit {
        text,
        anchor: anchor as i32,
        cursor: cursor as i32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_numbers_include_empty_and_trailing_lines() {
        assert_eq!(line_numbers(""), "1");
        assert_eq!(line_numbers("first\n\nlast\n"), "1\n2\n3\n4");
        let ten = line_numbers("x\n".repeat(9).as_str());
        assert_eq!(ten, " 1\n 2\n 3\n 4\n 5\n 6\n 7\n 8\n 9\n10");
    }

    #[test]
    fn tab_shift_tab_and_newline_preserve_positions() {
        let edit = indent("a\nb", 0, 3, false, false);
        assert_eq!(
            (edit.text.as_str(), edit.anchor, edit.cursor),
            ("    a\n    b", 4, 11)
        );
        let edit = indent(&edit.text, edit.anchor, edit.cursor, true, false);
        assert_eq!(
            (edit.text.as_str(), edit.anchor, edit.cursor),
            ("a\nb", 0, 3)
        );
        let edit = indent("  if (ok) {", 11, 11, false, true);
        assert_eq!(
            (edit.text.as_str(), edit.cursor),
            ("  if (ok) {\n      ", 18)
        );
        let edit = indent("é", 1, 1, false, false);
        assert_eq!((edit.text.as_str(), edit.cursor), ("    é", 4));
        let edit = indent("é\n  x\n", 6, 0, true, false);
        assert_eq!(
            (edit.text.as_str(), edit.anchor, edit.cursor),
            ("é\nx\n", 4, 0)
        );
        let edit = indent("one\ntwo", 4, 4, false, false);
        assert_eq!((edit.text.as_str(), edit.cursor), ("one\n    two", 8));
        let edit = indent("one\ntwo", 0, 4, false, false);
        assert_eq!(
            (edit.text.as_str(), edit.anchor, edit.cursor),
            ("    one\ntwo", 4, 8)
        );
    }
}
