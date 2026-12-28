use std::fmt;

use aes_gcm::{
    Aes256Gcm, Nonce,
    aead::{Aead, KeyInit, Payload},
};

pub(crate) const KEY_BYTES: usize = 32;
const FORMAT_VERSION: u8 = 1;
const NONCE_BYTES: usize = 12;
const TAG_BYTES: usize = 16;
const HEADER_BYTES: usize = 1 + NONCE_BYTES;

pub(crate) const CLIPBOARD_TEXT: &[u8] = b"shortcutbuddy.v1.clipboard_history.text";
pub(crate) const CLIPBOARD_IMAGE: &[u8] = b"shortcutbuddy.v1.clipboard_history.image";
pub(crate) const SNIPPET_TITLE: &[u8] = b"shortcutbuddy.v1.snippets.title";
pub(crate) const SNIPPET_CONTENT: &[u8] = b"shortcutbuddy.v1.snippets.content";
pub(crate) const SNIPPET_TAG: &[u8] = b"shortcutbuddy.v1.snippet_tags.tag";
pub(crate) const SNIPPET_TAG_NORMALIZED: &[u8] = b"shortcutbuddy.v1.snippet_tags.normalized";
pub(crate) const SCRIPT_SOURCE: &[u8] = b"shortcutbuddy.v1.buddybar_scripts.source";
pub(crate) const SCRIPT_STORAGE_VALUE: &[u8] = b"shortcutbuddy.v1.script_storage.value";
pub(crate) const EXPANSION_CONTENT: &[u8] = b"shortcutbuddy.v1.text_expansions.content";
pub(crate) const AI_API_KEY: &[u8] = b"shortcutbuddy.v1.ai.api_key";
pub(crate) const AI_OPENCODE_API_KEY: &[u8] = b"shortcutbuddy.v1.ai.opencode_api_key";
pub(crate) const AI_CLAUDE_API_KEY: &[u8] = b"shortcutbuddy.v1.ai.claude_api_key";
pub(crate) const AI_GEMINI_API_KEY: &[u8] = b"shortcutbuddy.v1.ai.gemini_api_key";
pub(crate) const HA_TOKEN: &[u8] = b"shortcutbuddy.v1.home_assistant.token";

#[derive(Debug)]
pub(crate) enum CryptoError {
    Random,
    Decrypt,
    InvalidFormat,
}

impl fmt::Display for CryptoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Random => formatter.write_str("secure random source failed"),
            Self::Decrypt => formatter.write_str("encrypted value could not be decrypted"),
            Self::InvalidFormat => formatter.write_str("encrypted value has an unsupported format"),
        }
    }
}

impl std::error::Error for CryptoError {}

pub(crate) struct Cipher {
    cipher: Aes256Gcm,
    key: [u8; KEY_BYTES],
}

impl Cipher {
    pub(crate) fn from_key(key: &[u8; KEY_BYTES]) -> Self {
        Self {
            cipher: Aes256Gcm::new_from_slice(key).expect("AES-256 key has a fixed valid length"),
            key: *key,
        }
    }

    pub(crate) fn duplicate(&self) -> Self {
        Self::from_key(&self.key)
    }

    pub(crate) fn generate_key() -> Result<[u8; KEY_BYTES], CryptoError> {
        let mut key = [0u8; KEY_BYTES];
        getrandom::fill(&mut key).map_err(|_| CryptoError::Random)?;
        Ok(key)
    }

    pub(crate) fn seal(&self, plaintext: &str, context: &[u8]) -> Result<Vec<u8>, CryptoError> {
        self.seal_bytes(plaintext.as_bytes(), context)
    }

    pub(crate) fn open(&self, envelope: &[u8], context: &[u8]) -> Result<String, CryptoError> {
        let plaintext = self.open_bytes(envelope, context)?;
        String::from_utf8(plaintext).map_err(|_| CryptoError::Decrypt)
    }

    pub(crate) fn seal_bytes(
        &self,
        plaintext: &[u8],
        context: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        let mut nonce_bytes = [0u8; NONCE_BYTES];
        getrandom::fill(&mut nonce_bytes).map_err(|_| CryptoError::Random)?;
        let nonce = Nonce::try_from(&nonce_bytes[..]).map_err(|_| CryptoError::Random)?;
        let ciphertext = self
            .cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: plaintext,
                    aad: context,
                },
            )
            .map_err(|_| CryptoError::Decrypt)?;
        let mut envelope = Vec::with_capacity(HEADER_BYTES + ciphertext.len());
        envelope.push(FORMAT_VERSION);
        envelope.extend_from_slice(&nonce[..]);
        envelope.extend_from_slice(&ciphertext);
        Ok(envelope)
    }

    pub(crate) fn open_bytes(
        &self,
        envelope: &[u8],
        context: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        if envelope.len() < HEADER_BYTES + TAG_BYTES {
            return Err(CryptoError::InvalidFormat);
        }
        if envelope[0] != FORMAT_VERSION {
            return Err(CryptoError::InvalidFormat);
        }
        let nonce =
            Nonce::try_from(&envelope[1..HEADER_BYTES]).map_err(|_| CryptoError::InvalidFormat)?;
        self.cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: &envelope[HEADER_BYTES..],
                    aad: context,
                },
            )
            .map_err(|_| CryptoError::Decrypt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cipher_with(key_byte: u8) -> Cipher {
        Cipher::from_key(&[key_byte; KEY_BYTES])
    }

    #[test]
    fn roundtrips_text_with_its_context() {
        let cipher = cipher_with(7);
        let sealed = cipher.seal("Über Café", SNIPPET_CONTENT).unwrap();
        assert_eq!(cipher.open(&sealed, SNIPPET_CONTENT).unwrap(), "Über Café");
    }

    #[test]
    fn same_text_uses_a_fresh_nonce_each_time() {
        let cipher = cipher_with(7);
        let first = cipher.seal("same", CLIPBOARD_TEXT).unwrap();
        let second = cipher.seal("same", CLIPBOARD_TEXT).unwrap();
        assert_ne!(first, second);
        assert_ne!(&first[1..HEADER_BYTES], &second[1..HEADER_BYTES]);
    }

    #[test]
    fn rejects_tampered_truncated_wrong_key_and_wrong_context() {
        let cipher = cipher_with(7);
        let sealed = cipher.seal("secret", CLIPBOARD_TEXT).unwrap();

        let mut tampered = sealed.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(matches!(
            cipher.open(&tampered, CLIPBOARD_TEXT),
            Err(CryptoError::Decrypt)
        ));
        assert!(matches!(
            cipher.open(&sealed[..HEADER_BYTES + TAG_BYTES - 1], CLIPBOARD_TEXT),
            Err(CryptoError::InvalidFormat)
        ));
        assert!(matches!(
            cipher.open(&sealed, SNIPPET_CONTENT),
            Err(CryptoError::Decrypt)
        ));
        assert!(matches!(
            cipher_with(8).open(&sealed, CLIPBOARD_TEXT),
            Err(CryptoError::Decrypt)
        ));

        let mut future = sealed.clone();
        future[0] = 2;
        assert!(matches!(
            cipher.open(&future, CLIPBOARD_TEXT),
            Err(CryptoError::InvalidFormat)
        ));
    }

    #[test]
    fn binary_payloads_roundtrip_with_their_own_context() {
        let cipher = cipher_with(7);
        let png = b"\x89PNG\r\n\x1a\nbinary\xff".to_vec();
        let sealed = cipher.seal_bytes(&png, CLIPBOARD_IMAGE).unwrap();
        assert_eq!(cipher.open_bytes(&sealed, CLIPBOARD_IMAGE).unwrap(), png);
        assert!(matches!(
            cipher.open_bytes(&sealed, CLIPBOARD_TEXT),
            Err(CryptoError::Decrypt)
        ));
        assert!(
            cipher
                .open(
                    &cipher.seal("text", CLIPBOARD_TEXT).unwrap(),
                    CLIPBOARD_IMAGE
                )
                .is_err()
        );
    }

    #[test]
    fn generated_keys_are_random_and_32_bytes_long() {
        let first = Cipher::generate_key().unwrap();
        let second = Cipher::generate_key().unwrap();
        assert_eq!(first.len(), KEY_BYTES);
        assert_ne!(first, second);
    }
}
