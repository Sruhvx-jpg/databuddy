use core::fmt;

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{CryptoError, EncryptedPayload, SecretCipher};

/// Builds the canonical AAD binding an encrypted data-connection secret to its owner and ID.
#[must_use]
pub fn build_connection_aad(user_id: Uuid, connection_id: Uuid) -> Vec<u8> {
    format!("databuddy:conn:{user_id}:{connection_id}").into_bytes()
}

/// AES-256-GCM AEAD cipher whose 32-byte key is zeroized automatically on drop.
#[derive(Clone)]
pub struct Aes256GcmCipher {
    key: Zeroizing<[u8; 32]>,
}

impl fmt::Debug for Aes256GcmCipher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Aes256GcmCipher")
            .field("key", &"[REDACTED]")
            .finish()
    }
}

impl Aes256GcmCipher {
    /// Creates a cipher from a 32-byte AES-256 key.
    #[must_use]
    pub fn new(key: [u8; 32]) -> Self {
        Self {
            key: Zeroizing::new(key),
        }
    }

    /// Creates a cipher from a byte slice that must be exactly 32 bytes long.
    pub fn from_slice(key: &[u8]) -> Result<Self, CryptoError> {
        let key_arr: [u8; 32] = key.try_into().map_err(|_| CryptoError::CipherError)?;
        Ok(Self::new(key_arr))
    }

    /// Creates a cipher from a 64-character hex-encoded 32-byte key.
    pub fn from_hex(hex_key: &str) -> Result<Self, CryptoError> {
        let decoded = Zeroizing::new(hex::decode(hex_key).map_err(|_| CryptoError::CipherError)?);
        Self::from_slice(&decoded)
    }

    /// Decrypts and authenticates ciphertext + AAD, returning plaintext wrapped in `Zeroizing`.
    pub fn decrypt_zeroizing(
        &self,
        payload: &EncryptedPayload,
        aad: &[u8],
    ) -> Result<Zeroizing<Vec<u8>>, CryptoError> {
        self.decrypt(payload, aad).map(Zeroizing::new)
    }

    fn build_cipher(&self) -> Aes256Gcm {
        let key = Key::<Aes256Gcm>::from(*self.key);
        Aes256Gcm::new(&key)
    }
}

impl SecretCipher for Aes256GcmCipher {
    fn encrypt(&self, plaintext: &[u8], aad: &[u8]) -> Result<EncryptedPayload, CryptoError> {
        let mut nonce_bytes = [0_u8; 12];
        getrandom::fill(&mut nonce_bytes).map_err(|_| CryptoError::CipherError)?;

        let cipher = self.build_cipher();
        let nonce = Nonce::from(nonce_bytes);
        let ciphertext = cipher
            .encrypt(
                &nonce,
                Payload {
                    msg: plaintext,
                    aad,
                },
            )
            .map_err(|_| CryptoError::CipherError)?;

        Ok(EncryptedPayload {
            nonce: nonce_bytes,
            ciphertext,
        })
    }

    fn decrypt(&self, payload: &EncryptedPayload, aad: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let cipher = self.build_cipher();
        let nonce = Nonce::from(payload.nonce);
        cipher
            .decrypt(
                &nonce,
                Payload {
                    msg: &payload.ciphertext,
                    aad,
                },
            )
            .map_err(|_| CryptoError::CipherError)
    }
}
