use serde_json::{Value, json};

pub(crate) const DEFAULT_MODEL: &str = "gpt-4o-mini";
pub(crate) const MAX_QUESTION_CHARS: usize = 8_000;
#[cfg(windows)]
const ENDPOINT: &str = "https://api.openai.com/v1/chat/completions";
#[cfg(windows)]
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(45);
#[cfg(windows)]
const BODY_LIMIT: u64 = 256 * 1024;
const DETAIL_LIMIT: usize = 300;
const SYSTEM_PROMPT: &str = "Answer the user's question directly in the same language as the question. Give a complete, self-contained answer without asking follow-up questions; if the question is ambiguous, state reasonable assumptions and answer. Return a JSON object with a short title (at most six words) and the answer.";

#[derive(Debug, Eq, PartialEq)]
pub(crate) struct AiAnswer {
    pub(crate) title: String,
    pub(crate) answer: String,
}

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum AiError {
    Http { status: u16, detail: Option<String> },
    Network,
    InvalidResponse,
}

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

pub(crate) fn request_body(model: &str, question: &str) -> String {
    json!({
        "model": model,
        "messages": [
            { "role": "system", "content": SYSTEM_PROMPT },
            { "role": "user", "content": question },
        ],
        "response_format": {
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
        },
    })
    .to_string()
}

pub(crate) fn parse_response_body(body: &str, fallback_title: &str) -> Result<AiAnswer, AiError> {
    let value: Value = serde_json::from_str(body).map_err(|_| AiError::InvalidResponse)?;
    let content = value["choices"][0]["message"]["content"]
        .as_str()
        .map(str::trim)
        .filter(|content| !content.is_empty())
        .ok_or(AiError::InvalidResponse)?;
    if let Ok(parsed) = serde_json::from_str::<Value>(content) {
        let title = parsed["title"]
            .as_str()
            .map(str::trim)
            .filter(|title| !title.is_empty());
        let answer = parsed["answer"].as_str().map(str::trim).unwrap_or("");
        if !answer.is_empty() {
            return Ok(AiAnswer {
                title: title.unwrap_or(fallback_title).to_owned(),
                answer: answer.to_owned(),
            });
        }
    }
    Ok(AiAnswer {
        title: fallback_title.to_owned(),
        answer: content.to_owned(),
    })
}

pub(crate) fn parse_error_detail(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    let message = value["error"]["message"].as_str()?.trim();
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
        AiError::Network => (
            crate::lang::t("Impossibile contattare il servizio AI. Controlla la connessione."),
            None,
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
pub(crate) fn ask(api_key: &str, model: &str, question: &str) -> Result<AiAnswer, AiError> {
    let config = ureq::config::Config::builder()
        .https_only(true)
        .http_status_as_error(false)
        .timeout_global(Some(TIMEOUT))
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build();
    let agent = config.new_agent();
    let body = request_body(model, question);
    let mut response = agent
        .post(ENDPOINT)
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .header("User-Agent", "ShortcutBuddy")
        .send(body.as_bytes())
        .map_err(|_| AiError::Network)?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(BODY_LIMIT)
        .read_to_string()
        .map_err(|_| AiError::Network)?;
    if !(200..300).contains(&status) {
        return Err(AiError::Http {
            status,
            detail: parse_error_detail(&body),
        });
    }
    parse_response_body(&body, fallback_title())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ask_prefix_requires_a_space_and_trims_the_question() {
        assert_eq!(parse_command(".ask cosa fa?", ".ask"), Some("cosa fa?"));
        assert_eq!(parse_command(".ASK   domanda  ", ".ask"), Some("domanda"));
        assert_eq!(parse_command(".ask", ".ask"), Some(""));
        assert_eq!(parse_command(".askcose", ".ask"), None);
        assert_eq!(parse_command("altro", ".ask"), None);
    }

    #[test]
    fn request_uses_strict_json_schema_for_title_and_answer() {
        let body: Value = serde_json::from_str(&request_body("gpt-test", "Perché?")).unwrap();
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
        assert!(error_message(&AiError::Network).contains("Impossibile contattare"));
        assert!(error_message(&AiError::InvalidResponse).contains("non valida"));
    }
}
