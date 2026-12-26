use serde::Deserialize;

const PROMPT_LIMIT: usize = 500;
const INPUT_LIMIT: usize = 4096;
const OPTION_LIMIT: usize = 120;
const MIN_OPTIONS: usize = 2;
const MAX_OPTIONS: usize = 20;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DialogKind {
    Message,
    Text,
    Password,
    Confirm,
    Choice,
}

pub(crate) struct DialogRequest {
    pub(crate) kind: DialogKind,
    pub(crate) prompt: String,
    pub(crate) input: String,
    pub(crate) options: Vec<String>,
}

#[derive(Deserialize)]
struct Request {
    prompt: String,
    #[serde(default)]
    initial: Option<String>,
    #[serde(default)]
    options: Option<Vec<String>>,
}

fn valid_prompt(text: &str) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= PROMPT_LIMIT
        && !text
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\t'))
}

fn valid_line(text: &str) -> bool {
    text.chars().count() <= INPUT_LIMIT && !text.chars().any(char::is_control)
}

impl DialogKind {
    pub(crate) fn code(self) -> i32 {
        match self {
            Self::Message => 1,
            Self::Text => 2,
            Self::Password => 3,
            Self::Confirm => 4,
            Self::Choice => 5,
        }
    }
}

impl DialogRequest {
    pub(crate) fn parse(operation: &str, data: Option<&str>) -> Result<Self, String> {
        let kind = match operation {
            "dialogs.message" => DialogKind::Message,
            "dialogs.text" => DialogKind::Text,
            "dialogs.password" => DialogKind::Password,
            "dialogs.confirm" => DialogKind::Confirm,
            "dialogs.choice" => DialogKind::Choice,
            _ => return Err("Unknown dialog type.".into()),
        };
        let request: Request = serde_json::from_str(data.ok_or("Invalid dialog request.")?)
            .map_err(|_| "Invalid dialog request.")?;
        if !valid_prompt(&request.prompt) {
            return Err("Dialog text must be 1–500 characters without control characters.".into());
        }
        let input = if kind == DialogKind::Text {
            request.initial.clone().unwrap_or_default()
        } else {
            String::new()
        };
        if !valid_line(&input) {
            return Err("Dialog initial text is invalid.".into());
        }
        let options = if kind == DialogKind::Choice {
            let options = request.options.ok_or("Choice options are required.")?;
            if !(MIN_OPTIONS..=MAX_OPTIONS).contains(&options.len()) {
                return Err("Choice needs 2 to 20 options.".into());
            }
            if options.iter().any(|option| {
                option.trim().is_empty()
                    || option.chars().count() > OPTION_LIMIT
                    || option.chars().any(char::is_control)
            }) {
                return Err(
                    "Choice options must be 1–120 characters without control characters.".into(),
                );
            }
            options
        } else {
            Vec::new()
        };
        Ok(Self {
            kind,
            prompt: request.prompt,
            input,
            options,
        })
    }

    pub(crate) fn text_response(&self, input: &str) -> Result<Option<String>, String> {
        if !valid_line(input) {
            return Err("Dialog response is invalid.".into());
        }
        Ok(Some(input.to_owned()))
    }

    pub(crate) fn confirm_response(&self, yes: bool) -> Result<Option<String>, String> {
        Ok(Some(if yes { "1" } else { "0" }.into()))
    }

    pub(crate) fn choice_response(&self, index: usize) -> Result<Option<String>, String> {
        self.options
            .get(index)
            .cloned()
            .map(Some)
            .ok_or_else(|| "Invalid choice.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(operation: &str, payload: &str) -> Result<DialogRequest, String> {
        DialogRequest::parse(operation, Some(payload))
    }

    #[test]
    fn dialogs_validate_prompts_inputs_and_options() {
        let message = parse("dialogs.message", r#"{"prompt":"Avviso"}"#).unwrap();
        assert_eq!(message.kind, DialogKind::Message);
        assert_eq!(
            message.text_response("ignored").unwrap(),
            Some("ignored".into())
        );
        assert_eq!(message.confirm_response(true).unwrap(), Some("1".into()));
        assert_eq!(message.confirm_response(false).unwrap(), Some("0".into()));

        let text = parse("dialogs.text", r#"{"prompt":"Nome","initial":"Mario"}"#).unwrap();
        assert_eq!(text.kind, DialogKind::Text);
        assert_eq!(text.input, "Mario");
        assert_eq!(text.text_response("").unwrap(), Some(String::new()));
        assert!(text.text_response(&"x".repeat(INPUT_LIMIT + 1)).is_err());
        assert!(text.text_response("due\nrighe").is_err());

        let password = parse("dialogs.password", r#"{"prompt":"PIN"}"#).unwrap();
        assert_eq!(password.kind, DialogKind::Password);
        assert!(password.input.is_empty());

        let choice = parse(
            "dialogs.choice",
            r#"{"prompt":"Colore","options":["Rosso","Blu"]}"#,
        )
        .unwrap();
        assert_eq!(choice.kind, DialogKind::Choice);
        assert_eq!(choice.choice_response(1).unwrap(), Some("Blu".into()));
        assert!(choice.choice_response(2).is_err());

        for (operation, payload) in [
            ("dialogs.message", r#"{"prompt":" "}"#),
            ("dialogs.message", r#"{"prompt":""}"#),
            (
                "dialogs.message",
                &format!(r#"{{"prompt":"{}"}}"#, "x".repeat(501)),
            ),
            (
                "dialogs.text",
                r#"{"prompt":"Nome","initial":"due\nrighe"}"#,
            ),
            (
                "dialogs.choice",
                r#"{"prompt":"Colore","options":["Solo"]}"#,
            ),
            (
                "dialogs.choice",
                &format!(
                    r#"{{"prompt":"Colore","options":[{}]}}"#,
                    (0..21)
                        .map(|i| format!("\"Opzione {i}\""))
                        .collect::<Vec<_>>()
                        .join(",")
                ),
            ),
            (
                "dialogs.choice",
                r#"{"prompt":"Colore","options":[" ", "Blu"]}"#,
            ),
            ("dialogs.choice", r#"{"prompt":"Colore"}"#),
            ("dialogs.unknown", r#"{"prompt":"Ciao"}"#),
        ] {
            assert!(parse(operation, payload).is_err(), "{operation}: {payload}");
        }
        assert!(DialogRequest::parse("dialogs.message", None).is_err());
        assert!(DialogRequest::parse("dialogs.message", Some("not json")).is_err());
    }
}
