use std::fmt;

use serde_json::Value;

pub(crate) const MAX_KEY_BYTES: usize = 64;
pub(crate) const MAX_VALUE_BYTES: usize = 64 * 1024;
pub(crate) const MAX_KEYS_PER_SCRIPT: i64 = 50;
pub(crate) const MAX_TOTAL_BYTES_PER_SCRIPT: i64 = 256 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum StorageOperation {
    Get,
    Set,
    Remove,
}

#[derive(Debug)]
pub(crate) struct StorageCall {
    pub(crate) operation: StorageOperation,
    pub(crate) key: String,
    pub(crate) value: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ScriptStorageError {
    InvalidKey,
    KeyTooLong,
    ValueTooLarge,
    TooManyKeys,
    TotalTooLarge,
    Database,
    Crypto,
    InvalidRequest,
}

impl fmt::Display for ScriptStorageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidKey => formatter
                .write_str("Storage key must be 1-64 ASCII letters, digits, '.', '_' or '-'."),
            Self::KeyTooLong => formatter.write_str("Storage key is too long."),
            Self::ValueTooLarge => {
                formatter.write_str("Storage value is too large (64 KiB maximum).")
            }
            Self::TooManyKeys => {
                formatter.write_str("Storage limit reached: at most 50 keys per script.")
            }
            Self::TotalTooLarge => {
                formatter.write_str("Storage limit reached: at most 256 KiB per script.")
            }
            Self::Database => formatter.write_str("Could not access script storage."),
            Self::Crypto => formatter.write_str("Could not read script storage."),
            Self::InvalidRequest => formatter.write_str("Invalid storage request."),
        }
    }
}

impl std::error::Error for ScriptStorageError {}

pub(crate) fn validate_key(key: &str) -> Result<(), ScriptStorageError> {
    if key.is_empty() {
        return Err(ScriptStorageError::InvalidKey);
    }
    if key.len() > MAX_KEY_BYTES {
        return Err(ScriptStorageError::KeyTooLong);
    }
    if !key
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(ScriptStorageError::InvalidKey);
    }
    Ok(())
}

pub(crate) fn validate_value(value: &str) -> Result<(), ScriptStorageError> {
    if value.len() > MAX_VALUE_BYTES {
        return Err(ScriptStorageError::ValueTooLarge);
    }
    Ok(())
}

pub(crate) fn parse_call(
    operation: &str,
    data: Option<&str>,
) -> Result<StorageCall, ScriptStorageError> {
    let operation = match operation {
        "storage.get" => StorageOperation::Get,
        "storage.set" => StorageOperation::Set,
        "storage.remove" => StorageOperation::Remove,
        _ => return Err(ScriptStorageError::InvalidRequest),
    };
    let payload = data.ok_or(ScriptStorageError::InvalidRequest)?;
    let payload: Value =
        serde_json::from_str(payload).map_err(|_| ScriptStorageError::InvalidRequest)?;
    let key = payload
        .get("key")
        .and_then(Value::as_str)
        .ok_or(ScriptStorageError::InvalidRequest)?
        .to_owned();
    let value = match operation {
        StorageOperation::Set => Some(
            payload
                .get("value")
                .and_then(Value::as_str)
                .ok_or(ScriptStorageError::InvalidRequest)?
                .to_owned(),
        ),
        StorageOperation::Get | StorageOperation::Remove => None,
    };
    Ok(StorageCall {
        operation,
        key,
        value,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_accept_ascii_identifier_characters_and_reject_others() {
        for key in ["a", "Note_1", "user.settings", "a-b", &"x".repeat(64)] {
            assert!(validate_key(key).is_ok(), "{key}");
        }
        for key in [
            "",
            "x".repeat(65).as_str(),
            "con spazio",
            "a/b",
            "café",
            "a\nb",
        ] {
            assert!(validate_key(key).is_err(), "{key}");
        }
    }

    #[test]
    fn values_are_limited_to_64_kib_and_requests_are_typed() {
        assert!(validate_value(&"x".repeat(MAX_VALUE_BYTES)).is_ok());
        assert_eq!(
            validate_value(&"x".repeat(MAX_VALUE_BYTES + 1)),
            Err(ScriptStorageError::ValueTooLarge)
        );
        let get = parse_call("storage.get", Some(r#"{"key":"note"}"#)).unwrap();
        assert_eq!(get.operation, StorageOperation::Get);
        assert_eq!(get.key, "note");
        assert_eq!(get.value, None);
        let set = parse_call("storage.set", Some(r#"{"key":"note","value":"ciao"}"#)).unwrap();
        assert_eq!(set.value.as_deref(), Some("ciao"));
        assert!(parse_call("storage.set", Some(r#"{"key":"note"}"#)).is_err());
        assert!(parse_call("storage.get", None).is_err());
        assert!(parse_call("storage.other", Some(r#"{"key":"note"}"#)).is_err());
    }
}
