use super::*;

pub(super) const ONBOARDING_KEY: &str = "onboarding";

impl History {
    pub(crate) fn onboarding_pending(&self) -> rusqlite::Result<bool> {
        let value: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM preferences WHERE key = ?1",
                [ONBOARDING_KEY],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value.as_deref() == Some("pending"))
    }

    pub(crate) fn finish_onboarding(&self) -> rusqlite::Result<()> {
        self.set_preference(ONBOARDING_KEY, "done")
    }

    pub(crate) fn preferences(&self) -> rusqlite::Result<HashMap<String, String>> {
        let mut statement = self
            .connection
            .prepare("SELECT key, value FROM preferences")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.collect()
    }

    pub(crate) fn set_preference(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        self.connection.execute(
            "INSERT INTO preferences (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub(crate) fn ai_api_key(
        &self,
        provider: crate::ai::AiProvider,
    ) -> rusqlite::Result<Option<String>> {
        let (preference, context) = ai_key_location(provider);
        let stored: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM preferences WHERE key = ?1",
                [preference],
                |row| row.get(0),
            )
            .optional()?;
        let Some(stored) = stored else {
            return Ok(None);
        };
        let sealed = decode_hex(&stored).ok_or(rusqlite::Error::InvalidQuery)?;
        let key = self.cipher.open(&sealed, context).map_err(crypto_error)?;
        if key.trim().is_empty() {
            return Ok(None);
        }
        Ok(Some(key))
    }

    pub(crate) fn set_ai_api_key(
        &self,
        provider: crate::ai::AiProvider,
        key: Option<&str>,
    ) -> rusqlite::Result<()> {
        let (preference, context) = ai_key_location(provider);
        match key {
            Some(key) => {
                let sealed = self.cipher.seal(key, context).map_err(crypto_error)?;
                self.set_preference(preference, &encode_hex(&sealed))
            }
            None => {
                self.connection
                    .execute("DELETE FROM preferences WHERE key = ?1", [preference])?;
                Ok(())
            }
        }
    }

    pub(crate) fn ha_token(&self) -> rusqlite::Result<Option<String>> {
        let stored: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM preferences WHERE key = ?1",
                [crate::settings::HA_TOKEN_KEY],
                |row| row.get(0),
            )
            .optional()?;
        let Some(stored) = stored else {
            return Ok(None);
        };
        let sealed = decode_hex(&stored).ok_or(rusqlite::Error::InvalidQuery)?;
        let token = self
            .cipher
            .open(&sealed, crypto::HA_TOKEN)
            .map_err(crypto_error)?;
        if token.trim().is_empty() {
            return Ok(None);
        }
        Ok(Some(token))
    }

    pub(crate) fn set_ha_token(&self, token: Option<&str>) -> rusqlite::Result<()> {
        match token {
            Some(token) => {
                let sealed = self
                    .cipher
                    .seal(token, crypto::HA_TOKEN)
                    .map_err(crypto_error)?;
                self.set_preference(crate::settings::HA_TOKEN_KEY, &encode_hex(&sealed))
            }
            None => {
                self.connection.execute(
                    "DELETE FROM preferences WHERE key = ?1",
                    [crate::settings::HA_TOKEN_KEY],
                )?;
                Ok(())
            }
        }
    }

    pub(crate) fn ai_opencode_session(&self) -> rusqlite::Result<String> {
        let existing: Option<String> = self
            .connection
            .query_row(
                "SELECT value FROM preferences WHERE key = ?1",
                [crate::settings::AI_OPENCODE_SESSION_KEY],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(existing) = existing {
            let trimmed = existing.trim();
            if !trimmed.is_empty()
                && trimmed.len() <= 128
                && trimmed
                    .chars()
                    .all(|value| value.is_ascii_alphanumeric() || value == '-')
            {
                return Ok(trimmed.to_owned());
            }
        }
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| rusqlite::Error::InvalidQuery)?;
        let session = encode_hex(&bytes);
        self.set_preference(crate::settings::AI_OPENCODE_SESSION_KEY, &session)?;
        Ok(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::*;

    #[test]
    fn ai_api_keys_are_encrypted_per_provider_and_can_be_removed() {
        use crate::ai::AiProvider;
        let openai_secret = "sk-test-openai-secret";
        let go_secret = "sk-test-opencode-secret";
        let db = TempDb::new();
        {
            let history = open(&db.0);
            assert_eq!(history.ai_api_key(AiProvider::OpenAi).unwrap(), None);
            assert_eq!(history.ai_api_key(AiProvider::OpenCodeGo).unwrap(), None);
            history
                .set_ai_api_key(AiProvider::OpenAi, Some(openai_secret))
                .unwrap();
            history
                .set_ai_api_key(AiProvider::OpenCodeGo, Some(go_secret))
                .unwrap();
            assert_eq!(
                history.ai_api_key(AiProvider::OpenAi).unwrap().as_deref(),
                Some(openai_secret)
            );
            assert_eq!(
                history
                    .ai_api_key(AiProvider::OpenCodeGo)
                    .unwrap()
                    .as_deref(),
                Some(go_secret)
            );
            let preferences = history.preferences().unwrap();
            for key in [
                crate::settings::AI_OPENAI_API_KEY_KEY,
                crate::settings::AI_OPENCODE_API_KEY_KEY,
            ] {
                let stored = preferences.get(key).unwrap();
                assert!(!stored.contains(openai_secret));
                assert!(!stored.contains(go_secret));
                assert!(!stored.is_empty());
            }
        }
        {
            let reopened = open(&db.0);
            assert_eq!(
                reopened.ai_api_key(AiProvider::OpenAi).unwrap().as_deref(),
                Some(openai_secret)
            );
            assert_eq!(
                reopened
                    .ai_api_key(AiProvider::OpenCodeGo)
                    .unwrap()
                    .as_deref(),
                Some(go_secret)
            );
        }
        {
            let wrong = History::open(&db.0, Cipher::from_key(&[7; crypto::KEY_BYTES])).unwrap();
            assert!(wrong.ai_api_key(AiProvider::OpenAi).is_err());
            assert!(wrong.ai_api_key(AiProvider::OpenCodeGo).is_err());
        }
        {
            let history = open(&db.0);
            history.set_ai_api_key(AiProvider::OpenAi, None).unwrap();
            assert_eq!(history.ai_api_key(AiProvider::OpenAi).unwrap(), None);
            assert_eq!(
                history
                    .ai_api_key(AiProvider::OpenCodeGo)
                    .unwrap()
                    .as_deref(),
                Some(go_secret)
            );
            assert!(
                !history
                    .preferences()
                    .unwrap()
                    .contains_key(crate::settings::AI_OPENAI_API_KEY_KEY)
            );
            history
                .set_ai_api_key(AiProvider::OpenCodeGo, None)
                .unwrap();
            assert_eq!(history.ai_api_key(AiProvider::OpenCodeGo).unwrap(), None);
        }
    }

    #[test]
    fn claude_api_key_is_encrypted_and_independent() {
        use crate::ai::AiProvider;
        let secret = "sk-ant-test-claude-secret";
        let db = TempDb::new();
        let history = open(&db.0);
        history
            .set_ai_api_key(AiProvider::Claude, Some(secret))
            .unwrap();
        assert_eq!(
            history.ai_api_key(AiProvider::Claude).unwrap().as_deref(),
            Some(secret)
        );
        assert_eq!(history.ai_api_key(AiProvider::OpenAi).unwrap(), None);
        let stored = history
            .preferences()
            .unwrap()
            .remove(crate::settings::AI_CLAUDE_API_KEY_KEY)
            .unwrap();
        assert!(!stored.contains(secret));
        assert!(!stored.is_empty());
        history.set_ai_api_key(AiProvider::Claude, None).unwrap();
        assert_eq!(history.ai_api_key(AiProvider::Claude).unwrap(), None);
    }

    #[test]
    fn gemini_api_key_is_encrypted_and_independent() {
        use crate::ai::AiProvider;
        let secret = "AIza-test-gemini-secret";
        let db = TempDb::new();
        let history = open(&db.0);
        history
            .set_ai_api_key(AiProvider::Gemini, Some(secret))
            .unwrap();
        assert_eq!(
            history.ai_api_key(AiProvider::Gemini).unwrap().as_deref(),
            Some(secret)
        );
        assert_eq!(history.ai_api_key(AiProvider::OpenAi).unwrap(), None);
        assert_eq!(history.ai_api_key(AiProvider::Claude).unwrap(), None);
        let stored = history
            .preferences()
            .unwrap()
            .remove(crate::settings::AI_GEMINI_API_KEY_KEY)
            .unwrap();
        assert!(!stored.contains(secret));
        assert!(!stored.is_empty());
        history.set_ai_api_key(AiProvider::Gemini, None).unwrap();
        assert_eq!(history.ai_api_key(AiProvider::Gemini).unwrap(), None);
    }

    #[test]
    fn home_assistant_token_is_encrypted_and_can_be_removed() {
        let secret = "eyJhbGciOiJIUzI1NiJ9.ha-test-secret";
        let db = TempDb::new();
        let history = open(&db.0);
        assert_eq!(history.ha_token().unwrap(), None);
        history.set_ha_token(Some(secret)).unwrap();
        assert_eq!(history.ha_token().unwrap().as_deref(), Some(secret));
        let stored = history
            .preferences()
            .unwrap()
            .remove(crate::settings::HA_TOKEN_KEY)
            .unwrap();
        assert!(!stored.contains(secret));
        history.set_ha_token(Some(secret)).unwrap();
        drop(history);
        let reopened = open(&db.0);
        assert_eq!(reopened.ha_token().unwrap().as_deref(), Some(secret));
        reopened.set_ha_token(None).unwrap();
        assert_eq!(reopened.ha_token().unwrap(), None);
    }

    #[test]
    fn opencode_session_is_generated_once_and_persists() {
        let db = TempDb::new();
        let first = {
            let history = open(&db.0);
            let session = history.ai_opencode_session().unwrap();
            assert_eq!(session.len(), 32);
            assert!(session.chars().all(|value| value.is_ascii_hexdigit()));
            assert_eq!(history.ai_opencode_session().unwrap(), session);
            session
        };
        let reopened = open(&db.0);
        assert_eq!(reopened.ai_opencode_session().unwrap(), first);
        reopened
            .set_preference(crate::settings::AI_OPENCODE_SESSION_KEY, "bad value!")
            .unwrap();
        let repaired = reopened.ai_opencode_session().unwrap();
        assert_ne!(repaired, "bad value!");
        assert_eq!(repaired.len(), 32);
    }
}
