use serde_json::{Value, json};

pub(crate) const MAX_QUESTION_CHARS: usize = 8_000;
const OPENAI_ENDPOINT: &str = "https://api.openai.com/v1/chat/completions";
const OPENCODE_GO_ENDPOINT: &str = "https://opencode.ai/inference/go/openai/v1/chat/completions";
const CLAUDE_ENDPOINT: &str = "https://api.anthropic.com/v1/messages";
const GEMINI_ENDPOINT: &str =
    "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions";
const CLAUDE_API_VERSION: &str = "2026-10-21";
const CLAUDE_MAX_TOKENS: u32 = 8_192;
#[cfg(windows)]
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(90);
#[cfg(windows)]
const BODY_LIMIT: u64 = 1024 * 1024;
const DETAIL_LIMIT: usize = 300;
const SYSTEM_PROMPT: &str = "Answer the user's question directly in the same language as the question. Give a complete, self-contained answer without asking follow-up questions; if the question is ambiguous, state reasonable assumptions and answer. Return only a JSON object with a short title (at most six words) and the answer, without markdown fences.";

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(crate) enum AiProvider {
    #[default]
    OpenAi,
    OpenCodeGo,
    Claude,
    Gemini,
}

impl AiProvider {
    pub(crate) const ALL: [Self; 4] = [Self::OpenAi, Self::OpenCodeGo, Self::Claude, Self::Gemini];

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::OpenCodeGo => "opencode_go",
            Self::Claude => "claude",
            Self::Gemini => "gemini",
        }
    }

    pub(crate) fn from_stored(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|provider| provider.as_str() == value)
    }

    pub(crate) fn index(self) -> i32 {
        Self::ALL
            .iter()
            .position(|provider| *provider == self)
            .unwrap_or(0) as i32
    }

    pub(crate) fn from_index(index: i32) -> Option<Self> {
        usize::try_from(index)
            .ok()
            .and_then(|index| Self::ALL.get(index).copied())
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI",
            Self::OpenCodeGo => "OpenCode Go",
            Self::Claude => "Claude",
            Self::Gemini => "Gemini",
        }
    }

    pub(crate) fn default_model(self) -> &'static str {
        match self {
            Self::OpenAi => "gpt-4o-mini",
            Self::OpenCodeGo => "deepseek-v4.1-flash",
            Self::Claude => "claude-sonnet-5-6",
            Self::Gemini => "gemini-3.8-flash",
        }
    }

    pub(crate) fn command_names(self) -> &'static [&'static str] {
        match self {
            Self::OpenAi => &["chatgpt", "openai"],
            Self::OpenCodeGo => &["opencode", "go"],
            Self::Claude => &["claude"],
            Self::Gemini => &["gemini"],
        }
    }

    pub(crate) fn from_command_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| {
            provider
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

    fn uses_structured_output(self) -> bool {
        matches!(self, Self::OpenAi)
    }
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct AiAnswer {
    pub(crate) title: String,
    pub(crate) answer: String,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum AiError {
    Http { status: u16, detail: Option<String> },
    Network(String),
    InvalidResponse,
}

fn endpoint(provider: AiProvider) -> &'static str {
    match provider {
        AiProvider::OpenAi => OPENAI_ENDPOINT,
        AiProvider::OpenCodeGo => OPENCODE_GO_ENDPOINT,
        AiProvider::Claude => CLAUDE_ENDPOINT,
        AiProvider::Gemini => GEMINI_ENDPOINT,
    }
}

fn provider_headers(
    provider: AiProvider,
    api_key: &str,
    session: Option<&str>,
) -> Vec<(&'static str, String)> {
    if provider == AiProvider::Claude {
        return vec![
            ("x-api-key", api_key.to_owned()),
            ("anthropic-version", CLAUDE_API_VERSION.to_owned()),
            ("Content-Type", "application/json".to_owned()),
            ("Accept", "application/json".to_owned()),
            ("User-Agent", "ShortcutBuddy".to_owned()),
        ];
    }
    let mut headers = vec![
        ("Authorization", format!("Bearer {api_key}")),
        ("Content-Type", "application/json".to_owned()),
        ("Accept", "application/json".to_owned()),
        ("User-Agent", "ShortcutBuddy".to_owned()),
    ];
    if provider == AiProvider::OpenCodeGo
        && let Some(session) = session.filter(|session| !session.is_empty())
    {
        headers.push(("x-opencode-session", session.to_owned()));
    }
    headers
}

pub(crate) fn request_body(provider: AiProvider, model: &str, question: &str) -> String {
    if provider == AiProvider::Claude {
        return json!({
            "model": model,
            "max_tokens": CLAUDE_MAX_TOKENS,
            "system": SYSTEM_PROMPT,
            "messages": [
                { "role": "user", "content": question },
            ],
        })
        .to_string();
    }
    let mut body = json!({
        "model": model,
        "messages": [
            { "role": "system", "content": SYSTEM_PROMPT },
            { "role": "user", "content": question },
        ],
    });
    if provider.uses_structured_output() {
        body["response_format"] = json!({
            "type": "json_schema",
            "json_schema": {
                "name": "ask_response",
                "strict": true,
                "schema": {
                    "type": "object",
                    "properties": {
                        "title": { "type": "string" },
                        "answer": { "type": "string" },
                    },
                    "required": ["title", "answer"],
                    "additionalProperties": false,
                },
            },
        });
    }
    body.to_string()
}

fn strip_code_fence(content: &str) -> &str {
    let trimmed = content.trim();
    let Some(rest) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    let rest = rest
        .strip_prefix("json")
        .or_else(|| rest.strip_prefix("JSON"))
        .unwrap_or(rest);
    let rest = rest.trim_start();
    rest.strip_suffix("```").unwrap_or(rest).trim()
}

fn parse_answer_content(content: &str, fallback_title: &str) -> AiAnswer {
    if let Ok(parsed) = serde_json::from_str::<Value>(strip_code_fence(content)) {
        let title = parsed["title"]
            .as_str()
            .map(str::trim)
            .filter(|title| !title.is_empty());
        let answer = parsed["answer"].as_str().map(str::trim).unwrap_or("");
        if !answer.is_empty() {
            return AiAnswer {
                title: title.unwrap_or(fallback_title).to_owned(),
                answer: answer.to_owned(),
            };
        }
    }
    AiAnswer {
        title: fallback_title.to_owned(),
        answer: content.to_owned(),
    }
}

pub(crate) fn parse_response_body(body: &str, fallback_title: &str) -> Result<AiAnswer, AiError> {
    let value: Value = serde_json::from_str(body).map_err(|_| AiError::InvalidResponse)?;
    let content = value["choices"][0]["message"]["content"]
        .as_str()
        .map(str::trim)
        .filter(|content| !content.is_empty())
        .ok_or(AiError::InvalidResponse)?;
    Ok(parse_answer_content(content, fallback_title))
}

pub(crate) fn parse_claude_response_body(
    body: &str,
    fallback_title: &str,
) -> Result<AiAnswer, AiError> {
    let value: Value = serde_json::from_str(body).map_err(|_| AiError::InvalidResponse)?;
    let content = value["content"]
        .as_array()
        .and_then(|blocks| {
            blocks.iter().find_map(|block| {
                (block["type"].as_str() == Some("text"))
                    .then(|| block["text"].as_str())
                    .flatten()
            })
        })
        .map(str::trim)
        .filter(|content| !content.is_empty())
        .ok_or(AiError::InvalidResponse)?;
    Ok(parse_answer_content(content, fallback_title))
}

pub(crate) fn parse_error_detail(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let root = value
        .as_array()
        .and_then(|items| items.first())
        .unwrap_or(&value);
    let message = root["error"]["message"].as_str()?.trim();
    if message.is_empty() {
        return None;
    }
    let detail: String = message.chars().take(DETAIL_LIMIT).collect();
    Some(detail)
}

pub(crate) fn error_message(error: &AiError) -> String {
    let (base, detail) = match error {
        AiError::Http { status, detail } => {
            let base = match status {
                401 | 403 => crate::lang::t("Chiave API non valida o non autorizzata."),
                404 => crate::lang::t("Modello non disponibile."),
                429 => crate::lang::t("Limite di richieste raggiunto. Riprova tra poco."),
                400..=499 => crate::lang::t("Richiesta rifiutata dal servizio AI."),
                _ => crate::lang::t("Il servizio AI non è disponibile."),
            };
            (base, detail.as_deref())
        }
        AiError::Network(detail) => (
            crate::lang::t("Impossibile contattare il servizio AI. Controlla la connessione."),
            Some(detail.as_str()),
        ),
        AiError::InvalidResponse => (crate::lang::t("Risposta AI non valida."), None),
    };
    match detail {
        Some(detail) if !detail.is_empty() => format!("{base} {detail}"),
        _ => base.to_owned(),
    }
}

pub(crate) fn thinking_text() -> String {
    crate::lang::t("Sto interrogando il modello…").to_owned()
}

pub(crate) fn fallback_title() -> &'static str {
    crate::lang::t("Risposta AI")
}

pub(crate) fn error_title() -> &'static str {
    crate::lang::t("Errore AI")
}

#[cfg(windows)]
fn http_agent() -> &'static ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::config::Config::builder()
            .https_only(true)
            .http_status_as_error(false)
            .timeout_global(Some(TIMEOUT))
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .provider(ureq::tls::TlsProvider::NativeTls)
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build()
            .new_agent()
    })
}

#[cfg(windows)]
pub(crate) fn ask(
    provider: AiProvider,
    api_key: &str,
    model: &str,
    session: Option<&str>,
    question: &str,
) -> Result<AiAnswer, AiError> {
    let agent = http_agent();
    let body = request_body(provider, model, question);
    let mut request = agent.post(endpoint(provider));
    for (name, value) in provider_headers(provider, api_key, session) {
        request = request.header(name, value.as_str());
    }
    let mut response = request
        .send(body.as_bytes())
        .map_err(|error| AiError::Network(error.to_string()))?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(BODY_LIMIT)
        .read_to_string()
        .map_err(|error| AiError::Network(error.to_string()))?;
    if !(200..300).contains(&status) {
        return Err(AiError::Http {
            status,
            detail: parse_error_detail(&body),
        });
    }
    if provider == AiProvider::Claude {
        parse_claude_response_body(&body, fallback_title())
    } else {
        parse_response_body(&body, fallback_title())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn providers_round_trip_through_stored_values_and_indices() {
        for provider in AiProvider::ALL {
            assert_eq!(AiProvider::from_stored(provider.as_str()), Some(provider));
            assert_eq!(AiProvider::from_index(provider.index()), Some(provider));
            assert!(!provider.label().is_empty());
            assert!(!provider.default_model().is_empty());
        }
        assert_eq!(AiProvider::default(), AiProvider::OpenAi);
        assert_eq!(AiProvider::from_stored("unknown"), None);
        assert_eq!(AiProvider::from_index(-1), None);
        assert_eq!(AiProvider::from_index(4), None);
        assert_eq!(
            AiProvider::from_command_name("ChatGPT"),
            Some(AiProvider::OpenAi)
        );
        assert_eq!(
            AiProvider::from_command_name("OPENAI"),
            Some(AiProvider::OpenAi)
        );
        assert_eq!(
            AiProvider::from_command_name("go"),
            Some(AiProvider::OpenCodeGo)
        );
        assert_eq!(
            AiProvider::from_command_name("opencode"),
            Some(AiProvider::OpenCodeGo)
        );
        assert_eq!(
            AiProvider::from_command_name("claude"),
            Some(AiProvider::Claude)
        );
        assert_eq!(
            AiProvider::from_command_name("gemini"),
            Some(AiProvider::Gemini)
        );
        assert_eq!(AiProvider::from_command_name("unknown"), None);
        assert!(AiProvider::OpenAi.reference_matches("ch"));
        assert!(!AiProvider::OpenAi.reference_matches("zz"));
        assert_eq!(
            AiProvider::OpenAi.reference_completion("ch").as_deref(),
            Some("atgpt")
        );
    }

    #[test]
    fn endpoints_and_session_header_are_provider_specific() {
        assert_eq!(endpoint(AiProvider::OpenAi), OPENAI_ENDPOINT);
        assert_eq!(endpoint(AiProvider::OpenCodeGo), OPENCODE_GO_ENDPOINT);
        let openai = provider_headers(AiProvider::OpenAi, "key", Some("session"));
        assert!(
            openai
                .iter()
                .any(|(name, value)| *name == "Authorization" && value == "Bearer key")
        );
        assert!(!openai.iter().any(|(name, _)| *name == "x-opencode-session"));
        let go = provider_headers(AiProvider::OpenCodeGo, "key", Some("session"));
        assert!(
            go.iter()
                .any(|(name, value)| *name == "x-opencode-session" && value == "session")
        );
        let go_without_session = provider_headers(AiProvider::OpenCodeGo, "key", None);
        assert!(
            !go_without_session
                .iter()
                .any(|(name, _)| *name == "x-opencode-session")
        );
        assert_eq!(endpoint(AiProvider::Claude), CLAUDE_ENDPOINT);
        let claude = provider_headers(AiProvider::Claude, "key", None);
        assert!(
            claude
                .iter()
                .any(|(name, value)| *name == "x-api-key" && value == "key")
        );
        assert!(
            claude
                .iter()
                .any(|(name, value)| *name == "anthropic-version" && value == CLAUDE_API_VERSION)
        );
        assert!(!claude.iter().any(|(name, _)| *name == "Authorization"));
        assert!(!claude.iter().any(|(name, _)| *name == "x-opencode-session"));
        assert_eq!(endpoint(AiProvider::Gemini), GEMINI_ENDPOINT);
        let gemini = provider_headers(AiProvider::Gemini, "key", None);
        assert!(
            gemini
                .iter()
                .any(|(name, value)| *name == "Authorization" && value == "Bearer key")
        );
        assert!(!gemini.iter().any(|(name, _)| *name == "x-opencode-session"));
        assert!(!gemini.iter().any(|(name, _)| *name == "x-api-key"));
    }

    #[test]
    fn ask_prefix_requires_a_space_and_trims_the_question() {
        assert_eq!(
            crate::command::parse_command(".ask cosa fa?", ".ask"),
            Some("cosa fa?")
        );
        assert_eq!(
            crate::command::parse_command(".ASK   domanda  ", ".ask"),
            Some("domanda")
        );
        assert_eq!(crate::command::parse_command(".ask", ".ask"), Some(""));
        assert_eq!(crate::command::parse_command(".askcose", ".ask"), None);
        assert_eq!(crate::command::parse_command("altro", ".ask"), None);
    }

    #[test]
    fn openai_request_uses_strict_json_schema() {
        let body: Value =
            serde_json::from_str(&request_body(AiProvider::OpenAi, "gpt-test", "Perché?")).unwrap();
        assert_eq!(body["model"], "gpt-test");
        assert_eq!(body["messages"][1]["content"], "Perché?");
        assert_eq!(body["messages"][0]["role"], "system");
        let format = &body["response_format"];
        assert_eq!(format["type"], "json_schema");
        assert_eq!(format["json_schema"]["strict"], true);
        let schema = &format["json_schema"]["schema"];
        assert_eq!(schema["required"], json!(["title", "answer"]));
        assert_eq!(schema["additionalProperties"], false);
    }

    #[test]
    fn opencode_request_relies_on_prompt_json_without_response_format() {
        let body: Value = serde_json::from_str(&request_body(
            AiProvider::OpenCodeGo,
            "deepseek-v4.1-flash",
            "Domanda",
        ))
        .unwrap();
        assert_eq!(body["model"], "deepseek-v4.1-flash");
        assert_eq!(body["messages"][1]["content"], "Domanda");
        assert!(body.get("response_format").is_none());
    }

    #[test]
    fn gemini_request_uses_openai_compatible_body_without_response_format() {
        let body: Value = serde_json::from_str(&request_body(
            AiProvider::Gemini,
            "gemini-3.8-flash",
            "Domanda",
        ))
        .unwrap();
        assert_eq!(body["model"], "gemini-3.8-flash");
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["content"], "Domanda");
        assert!(body.get("response_format").is_none());
    }

    #[test]
    fn claude_request_uses_messages_api_with_top_level_system_and_max_tokens() {
        let body: Value = serde_json::from_str(&request_body(
            AiProvider::Claude,
            "claude-sonnet-5-6",
            "Domanda",
        ))
        .unwrap();
        assert_eq!(body["model"], "claude-sonnet-5-6");
        assert_eq!(body["max_tokens"], CLAUDE_MAX_TOKENS);
        assert!(body["system"].as_str().is_some());
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["messages"][0]["content"], "Domanda");
        assert!(body.get("response_format").is_none());
    }

    #[test]
    fn claude_response_reads_the_first_text_block_and_falls_back_on_bad_json() {
        let body = json!({
            "content": [
                { "type": "thinking", "thinking": "..." },
                { "type": "text", "text": "{\"title\":\"Titolo\",\"answer\":\"Testo\"}" }
            ]
        })
        .to_string();
        assert_eq!(
            parse_claude_response_body(&body, "Fallback"),
            Ok(AiAnswer {
                title: "Titolo".into(),
                answer: "Testo".into(),
            })
        );
        let raw = json!({
            "content": [{ "type": "text", "text": "Testo grezzo" }]
        })
        .to_string();
        assert_eq!(
            parse_claude_response_body(&raw, "Fallback"),
            Ok(AiAnswer {
                title: "Fallback".into(),
                answer: "Testo grezzo".into(),
            })
        );
        assert_eq!(
            parse_claude_response_body(r#"{"content":[{"type":"thinking"}]}"#, "Fallback"),
            Err(AiError::InvalidResponse)
        );
        assert_eq!(
            parse_claude_response_body("not json", "Fallback"),
            Err(AiError::InvalidResponse)
        );
    }

    #[test]
    fn response_parses_structured_json_with_a_fallback_for_raw_content() {
        let structured = json!({
            "choices": [{ "message": { "content": "{\"title\":\"Titolo\",\"answer\":\"Testo\"}" } }]
        })
        .to_string();
        assert_eq!(
            parse_response_body(&structured, "Fallback"),
            Ok(AiAnswer {
                title: "Titolo".into(),
                answer: "Testo".into(),
            })
        );

        let fenced = json!({
            "choices": [{ "message": { "content": "```json\n{\"title\":\"Titolo\",\"answer\":\"Testo\"}\n```" } }]
        })
        .to_string();
        assert_eq!(
            parse_response_body(&fenced, "Fallback"),
            Ok(AiAnswer {
                title: "Titolo".into(),
                answer: "Testo".into(),
            })
        );

        let untitled = json!({
            "choices": [{ "message": { "content": "{\"title\":\"\",\"answer\":\"Testo\"}" } }]
        })
        .to_string();
        assert_eq!(
            parse_response_body(&untitled, "Fallback").unwrap().title,
            "Fallback"
        );

        let raw = json!({
            "choices": [{ "message": { "content": "Testo semplice" } }]
        })
        .to_string();
        assert_eq!(
            parse_response_body(&raw, "Fallback"),
            Ok(AiAnswer {
                title: "Fallback".into(),
                answer: "Testo semplice".into(),
            })
        );

        assert_eq!(
            parse_response_body("non json", "Fallback"),
            Err(AiError::InvalidResponse)
        );
        assert_eq!(
            parse_response_body(r#"{"choices":[]}"#, "Fallback"),
            Err(AiError::InvalidResponse)
        );
    }

    #[test]
    fn provider_error_details_are_bounded_and_optional() {
        assert_eq!(
            parse_error_detail(r#"{"error":{"message":"  Modello assente  "}}"#),
            Some("Modello assente".into())
        );
        assert_eq!(parse_error_detail(r#"{"error":{}}"#), None);
        assert_eq!(parse_error_detail("not json"), None);
        assert_eq!(
            parse_error_detail(r#"[{"error":{"message":"Chiave non valida"}}]"#),
            Some("Chiave non valida".into())
        );
        let long = format!(
            "{{\"error\":{{\"message\":\"{}\"}}}}",
            "x".repeat(DETAIL_LIMIT + 50)
        );
        assert_eq!(
            parse_error_detail(&long).unwrap().chars().count(),
            DETAIL_LIMIT
        );
    }

    #[test]
    fn errors_map_to_localized_messages_with_details_only_when_present() {
        let error = AiError::Http {
            status: 401,
            detail: Some("bad key".into()),
        };
        assert!(error_message(&error).contains("Chiave API non valida"));
        assert!(error_message(&error).contains("bad key"));
        let rate = AiError::Http {
            status: 429,
            detail: None,
        };
        assert!(error_message(&rate).contains("Limite di richieste"));
        let network = AiError::Network("reset".into());
        assert!(error_message(&network).contains("Impossibile contattare"));
        assert!(error_message(&network).contains("reset"));
        assert!(error_message(&AiError::InvalidResponse).contains("non valida"));
    }
}
