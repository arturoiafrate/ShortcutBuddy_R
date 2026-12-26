pub(crate) const MAX_QUERY_CHARS: usize = 2_000;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum SearchEngine {
    #[default]
    DuckDuckGo,
    Google,
}

impl SearchEngine {
    pub(crate) const ALL: [Self; 2] = [Self::DuckDuckGo, Self::Google];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "duckduckgo",
            Self::Google => "google",
        }
    }

    pub(crate) fn from_stored(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|engine| engine.as_str() == value)
    }

    pub(crate) fn index(self) -> i32 {
        Self::ALL
            .iter()
            .position(|engine| *engine == self)
            .unwrap_or(0) as i32
    }

    pub(crate) fn from_index(index: i32) -> Option<Self> {
        usize::try_from(index)
            .ok()
            .and_then(|index| Self::ALL.get(index).copied())
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Google => "Google",
        }
    }

    pub(crate) fn base_url(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "https://duckduckgo.com/",
            Self::Google => "https://www.google.com/search",
        }
    }

    pub(crate) fn command_names(self) -> &'static [&'static str] {
        match self {
            Self::DuckDuckGo => &["duckduckgo", "ddg"],
            Self::Google => &["google"],
        }
    }

    pub(crate) fn from_command_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|engine| {
            engine
                .command_names()
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(name))
        })
    }

    pub(crate) fn reference_matches(self, partial: &str) -> bool {
        crate::command::reference_matches(partial, self.command_names())
    }

    pub(crate) fn reference_completion(self, partial: &str) -> Option<String> {
        crate::command::first_alias_suffix(partial, self.command_names())
    }
}

pub(crate) fn encode_query(query: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(query.len());
    for byte in query.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(*byte));
        } else if *byte == b' ' {
            encoded.push_str("%20");
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}

pub(crate) fn search_url(engine: SearchEngine, query: &str) -> String {
    match engine {
        SearchEngine::DuckDuckGo => {
            format!("{}?q={}", engine.base_url(), encode_query(query.trim()))
        }
        SearchEngine::Google => {
            format!("{}?q={}", engine.base_url(), encode_query(query.trim()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engines_round_trip_through_stored_values_and_indices() {
        for engine in SearchEngine::ALL {
            assert_eq!(SearchEngine::from_stored(engine.as_str()), Some(engine));
            assert_eq!(SearchEngine::from_index(engine.index()), Some(engine));
            assert!(!engine.label().is_empty());
        }
        assert_eq!(SearchEngine::default(), SearchEngine::DuckDuckGo);
        assert_eq!(SearchEngine::from_stored("bing"), None);
        assert_eq!(SearchEngine::from_index(-1), None);
        assert_eq!(SearchEngine::from_index(2), None);
        assert_eq!(
            SearchEngine::from_command_name("DDG"),
            Some(SearchEngine::DuckDuckGo)
        );
        assert_eq!(
            SearchEngine::from_command_name("duckduckgo"),
            Some(SearchEngine::DuckDuckGo)
        );
        assert_eq!(
            SearchEngine::from_command_name("Google"),
            Some(SearchEngine::Google)
        );
        assert_eq!(SearchEngine::from_command_name("bing"), None);
        assert!(SearchEngine::DuckDuckGo.reference_matches("du"));
        assert_eq!(
            SearchEngine::DuckDuckGo
                .reference_completion("d")
                .as_deref(),
            Some("uckduckgo")
        );
    }

    #[test]
    fn query_encoding_handles_unicode_reserved_and_space_characters() {
        assert_eq!(encode_query("ciao mondo"), "ciao%20mondo");
        assert_eq!(encode_query("caffè & tè"), "caff%C3%A8%20%26%20t%C3%A8");
        assert_eq!(encode_query("a#b?c%d/e"), "a%23b%3Fc%25d%2Fe");
        assert_eq!(encode_query("A-z_0.9~"), "A-z_0.9~");
        assert_eq!(encode_query("😀"), "%F0%9F%98%80");
    }

    #[test]
    fn search_urls_use_the_selected_engine_and_trim_the_query() {
        assert_eq!(
            search_url(SearchEngine::DuckDuckGo, "  ciao mondo  "),
            "https://duckduckgo.com/?q=ciao%20mondo"
        );
        assert_eq!(
            search_url(SearchEngine::Google, "caffè & tè"),
            "https://www.google.com/search?q=caff%C3%A8%20%26%20t%C3%A8"
        );
    }
}
