pub(crate) const BUILTINS: [&str; 4] = ["date", "time", "datetime", "weekday"];

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        && !BUILTINS
            .iter()
            .any(|builtin| name.eq_ignore_ascii_case(builtin))
}

pub(crate) fn matches(name: &str, query: &str) -> bool {
    name.to_lowercase().starts_with(&query.to_lowercase())
}

#[derive(Clone, Copy)]
pub(crate) struct LocalDateTime {
    pub(crate) year: u16,
    pub(crate) month: u16,
    pub(crate) day: u16,
    pub(crate) weekday: u16,
    pub(crate) hour: u16,
    pub(crate) minute: u16,
}

pub(crate) fn expand_builtin(
    name: &str,
    now: LocalDateTime,
    date_format: &str,
    time_format: &str,
) -> Option<String> {
    let date = match date_format {
        "iso" => format!("{:04}-{:02}-{:02}", now.year, now.month, now.day),
        "long" => {
            let month = [
                "gennaio",
                "febbraio",
                "marzo",
                "aprile",
                "maggio",
                "giugno",
                "luglio",
                "agosto",
                "settembre",
                "ottobre",
                "novembre",
                "dicembre",
            ]
            .get(usize::from(now.month.checked_sub(1)?))?;
            format!("{} {} {}", now.day, month, now.year)
        }
        _ => format!("{:02}/{:02}/{:04}", now.day, now.month, now.year),
    };
    let time = if time_format == "12" {
        format!(
            "{:02}:{:02} {}",
            (now.hour + 11) % 12 + 1,
            now.minute,
            if now.hour < 12 { "AM" } else { "PM" }
        )
    } else {
        format!("{:02}:{:02}", now.hour, now.minute)
    };
    match name {
        "date" => Some(date),
        "time" => Some(time),
        "datetime" => Some(format!("{date} {time}")),
        "weekday" => [
            "domenica",
            "lunedì",
            "martedì",
            "mercoledì",
            "giovedì",
            "venerdì",
            "sabato",
        ]
        .get(usize::from(now.weekday))
        .map(|day| (*day).to_owned()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_filter_are_unambiguous() {
        assert!(valid_name("firma-2"));
        assert!(!valid_name("DATE"));
        assert!(!valid_name(""));
        assert!(!valid_name("mia firma"));
        assert!(matches("Firma", "fi"));
        assert!(!matches("Firma", "ma"));
    }

    #[test]
    fn builtins_use_selected_formats_and_local_weekday() {
        let now = LocalDateTime {
            year: 2026,
            month: 12,
            day: 25,
            weekday: 5,
            hour: 14,
            minute: 30,
        };
        assert_eq!(
            expand_builtin("date", now, "short", "24").as_deref(),
            Some("25/12/2026")
        );
        assert_eq!(
            expand_builtin("time", now, "short", "24").as_deref(),
            Some("14:30")
        );
        assert_eq!(
            expand_builtin("datetime", now, "iso", "12").as_deref(),
            Some("2026-12-25 02:30 PM")
        );
        assert_eq!(
            expand_builtin("weekday", now, "long", "24").as_deref(),
            Some("venerdì")
        );
        assert_eq!(
            expand_builtin("date", now, "long", "24").as_deref(),
            Some("25 dicembre 2026")
        );
    }
}
