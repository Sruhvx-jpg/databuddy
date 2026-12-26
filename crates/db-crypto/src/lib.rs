#![forbid(unsafe_code)]

mod cipher;
mod hash;
mod jwt;
mod password;
mod ssrf;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

pub use crate::cipher::{Aes256GcmCipher, build_connection_aad};
pub use crate::hash::{constant_time_eq, sha256_hex};
pub use crate::jwt::JwtService;
pub use crate::password::Argon2PasswordHasher;
pub use crate::ssrf::SsrfValidator;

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
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use time::OffsetDateTime;

    use super::*;

    #[test]
    fn crypto_error_ssrf_display() {
        let err = CryptoError::SsrfBlocked("169.254.169.254".to_owned());
        assert!(err.to_string().contains("169.254.169.254"));
    }

    #[test]
    fn argon2_hash_verify_and_wrong_password() -> Result<(), CryptoError> {
        let hasher = Argon2PasswordHasher::new_with_params(1024, 1, 1)?;
        let hash_a = hasher.hash_password("correct-horse-battery-staple")?;
        let hash_b = hasher.hash_password("correct-horse-battery-staple")?;

        assert!(hash_a.starts_with("$argon2id$"));
        assert_ne!(hash_a, hash_b);
        assert!(hasher.verify_password("correct-horse-battery-staple", &hash_a)?);
        assert!(!hasher.verify_password("wrong-password", &hash_a)?);
        assert!(matches!(
            hasher.verify_password("any", "not-a-phc-string"),
            Err(CryptoError::PasswordError)
        ));
        Ok(())
    }

    #[test]
    fn aes_gcm_roundtrip_wrong_aad_and_tampered_ciphertext() -> Result<(), CryptoError> {
        let cipher = Aes256GcmCipher::new([0x42_u8; 32]);
        let user_id = Uuid::new_v4();
        let conn_id = Uuid::new_v4();
        let other_conn_id = Uuid::new_v4();

        let aad = build_connection_aad(user_id, conn_id);
        let wrong_aad = build_connection_aad(user_id, other_conn_id);
        let secret = b"postgres://user:supersecret@db.example.com:5432/analytics";

        let encrypted = cipher.encrypt(secret, &aad)?;
        assert_ne!(encrypted.ciphertext, secret);

        let decrypted = cipher.decrypt(&encrypted, &aad)?;
        assert_eq!(decrypted, secret);

        let decrypted_zero = cipher.decrypt_zeroizing(&encrypted, &aad)?;
        assert_eq!(decrypted_zero.as_slice(), secret);

        assert!(matches!(
            cipher.decrypt(&encrypted, &wrong_aad),
            Err(CryptoError::CipherError)
        ));

        let mut tampered_ct = encrypted.clone();
        if let Some(first) = tampered_ct.ciphertext.first_mut() {
            *first ^= 0xff;
        }
        assert!(matches!(
            cipher.decrypt(&tampered_ct, &aad),
            Err(CryptoError::CipherError)
        ));

        let mut tampered_nonce = encrypted;
        tampered_nonce.nonce[0] ^= 0xff;
        assert!(matches!(
            cipher.decrypt(&tampered_nonce, &aad),
            Err(CryptoError::CipherError)
        ));
        Ok(())
    }

    #[test]
    fn jwt_issue_verify_expired_tampered_and_alg_none() -> Result<(), CryptoError> {
        let jwt = JwtService::new(b"super-secret-signing-key-32bytes!".to_vec())?;
        let user_id = Uuid::new_v4();

        let token = jwt.issue(user_id, 3600)?;
        let claims = jwt.verify(&token)?;
        assert_eq!(claims.sub, user_id);
        assert!(claims.exp > claims.iat);

        // Expired token rejected
        let past = OffsetDateTime::now_utc().unix_timestamp() - 120;
        let expired_token = jwt.issue_at(user_id, past, 60)?;
        assert!(matches!(
            jwt.verify(&expired_token),
            Err(CryptoError::TokenError)
        ));

        // Tampered payload rejected
        let parts: Vec<&str> = token.split('.').collect();
        assert_eq!(parts.len(), 3);
        let tampered_claims = JwtClaims {
            sub: Uuid::new_v4(),
            jti: claims.jti,
            iat: claims.iat,
            exp: claims.exp,
        };
        let tampered_payload_json =
            serde_json::to_vec(&tampered_claims).map_err(|_| CryptoError::TokenError)?;
        let tampered_payload_b64 = URL_SAFE_NO_PAD.encode(tampered_payload_json);
        let tampered_token = format!("{}.{}.{}", parts[0], tampered_payload_b64, parts[2]);
        assert!(matches!(
            jwt.verify(&tampered_token),
            Err(CryptoError::TokenError)
        ));

        // alg: none attack rejected even with empty or arbitrary signature
        let none_header_b64 = URL_SAFE_NO_PAD.encode(br#"{"alg":"none","typ":"JWT"}"#);
        let none_token = format!("{}.{}.", none_header_b64, parts[1]);
        assert!(matches!(
            jwt.verify(&none_token),
            Err(CryptoError::TokenError)
        ));

        let none_token_with_sig = format!("{}.{}.{}", none_header_b64, parts[1], parts[2]);
        assert!(matches!(
            jwt.verify(&none_token_with_sig),
            Err(CryptoError::TokenError)
        ));
        Ok(())
    }

    #[test]
    fn constant_time_eq_and_sha256_known_vector() {
        assert!(constant_time_eq(b"databuddy", b"databuddy"));
        assert!(!constant_time_eq(b"databuddy", b"databuddz"));
        assert!(!constant_time_eq(b"short", b"longer-slice"));

        // NIST FIPS 180-4 test vector for "abc"
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn ssrf_validator_blocks_private_and_allows_public_ips() -> Result<(), CryptoError> {
        let strict = SsrfValidator::new(false);

        let blocked_hosts = [
            "0.0.0.0",
            "127.0.0.1",
            "10.0.0.1",
            "100.64.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "192.168.1.1",
            "224.0.0.1",
            "240.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "fc00::1",
            "fe80::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:169.254.169.254",
            "[::1]",
            "localhost",
        ];

        for host in blocked_hosts {
            assert!(
                matches!(strict.validate_host(host), Err(CryptoError::SsrfBlocked(_))),
                "expected {host} to be blocked"
            );
        }

        // URL validation also blocks private IPs, localhost DNS, and unsafe schemes
        assert!(matches!(
            strict.validate_url("http://169.254.169.254/latest/meta-data/"),
            Err(CryptoError::SsrfBlocked(_))
        ));
        assert!(matches!(
            strict.validate_url("http://localhost:8080/health"),
            Err(CryptoError::SsrfBlocked(_))
        ));
        assert!(matches!(
            strict.validate_url("http://[::ffff:127.0.0.1]:8080/admin"),
            Err(CryptoError::SsrfBlocked(_))
        ));
        assert!(matches!(
            strict.validate_url("file:///etc/passwd"),
            Err(CryptoError::SsrfBlocked(_))
        ));

        // Public IPs are allowed
        strict.validate_ip(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)))?;
        strict.validate_ip(IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)))?;
        strict.validate_host("1.1.1.1")?;
        strict.validate_host("8.8.8.8")?;
        strict.validate_ip(IpAddr::V6(Ipv6Addr::new(
            0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111,
        )))?;
        let parsed = strict.validate_url("https://1.1.1.1/data.parquet")?;
        assert_eq!(parsed.host_str(), Some("1.1.1.1"));

        // Private endpoints allowed when explicitly configured
        let permissive = SsrfValidator::new(true);
        permissive.validate_host("127.0.0.1")?;
        permissive.validate_host("10.0.0.1")?;
        permissive.validate_host("::1")?;
        permissive.validate_url("postgres://user:pass@127.0.0.1:5432/db")?;

        Ok(())
    }
}
