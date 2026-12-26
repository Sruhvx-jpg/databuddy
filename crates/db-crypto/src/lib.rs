#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

/// Frozen cryptographic and SSRF boundary errors (implemented in Sprint 1).
#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("password hashing or verification failed")]
    PasswordError,
    #[error("encryption or decryption failed")]
    CipherError,
    #[error("invalid or expired token")]
    TokenError,
    #[error("blocked private or disallowed endpoint: {0}")]
    SsrfBlocked(String),
}

/// JWT payload claims bound to an authenticated Databuddy user session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JwtClaims {
    pub sub: Uuid,
    pub jti: Uuid,
    pub iat: i64,
    pub exp: i64,
}

/// AES-256-GCM ciphertext bundle (random 96-bit nonce + authenticated ciphertext).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedPayload {
    pub nonce: [u8; 12],
    pub ciphertext: Vec<u8>,
}

/// Frozen password hashing contract (Argon2id in Sprint 1).
pub trait PasswordHasher: Send + Sync {
    fn hash_password(&self, password: &str) -> Result<String, CryptoError>;
    fn verify_password(&self, password: &str, hash: &str) -> Result<bool, CryptoError>;
}

/// Frozen AEAD cipher contract (AES-256-GCM + AAD bound to `user_id:connection_id`).
pub trait SecretCipher: Send + Sync {
    fn encrypt(&self, plaintext: &[u8], aad: &[u8]) -> Result<EncryptedPayload, CryptoError>;
    fn decrypt(&self, payload: &EncryptedPayload, aad: &[u8]) -> Result<Vec<u8>, CryptoError>;
}

/// Frozen post-DNS SSRF endpoint validation contract.
pub trait EndpointValidator: Send + Sync {
    fn validate_host(&self, host: &str) -> Result<(), CryptoError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crypto_error_ssrf_display() {
        let err = CryptoError::SsrfBlocked("169.254.169.254".to_owned());
        assert!(err.to_string().contains("169.254.169.254"));
    }
}
