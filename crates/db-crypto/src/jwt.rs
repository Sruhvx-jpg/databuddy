use core::fmt;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::hash::constant_time_eq;
use crate::{CryptoError, JwtClaims};

type HmacSha256 = Hmac<Sha256>;

const HEADER_ALG_HS256: &str = "HS256";
const HEADER_TYP_JWT: &str = "JWT";

#[derive(Debug, Serialize, Deserialize)]
struct JwtHeader {
    alg: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    typ: Option<String>,
}

/// Pure-Rust RFC 7519 HS256 JWT issuer and verifier.
#[derive(Clone)]
pub struct JwtService {
    secret: Zeroizing<Vec<u8>>,
}

impl fmt::Debug for JwtService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JwtService")
            .field("secret", &"[REDACTED]")
            .finish()
    }
}

impl JwtService {
    /// Creates an HS256 JWT service from a non-empty signing secret.
    pub fn new(secret: impl Into<Vec<u8>>) -> Result<Self, CryptoError> {
        let secret = Zeroizing::new(secret.into());
        if secret.is_empty() {
            return Err(CryptoError::TokenError);
        }
        Ok(Self { secret })
    }

    /// Issues a signed HS256 JWT for `user_id` valid for `ttl_seconds` from now.
    pub fn issue(&self, user_id: Uuid, ttl_seconds: u64) -> Result<String, CryptoError> {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        self.issue_at(user_id, now, ttl_seconds)
    }

    /// Issues a signed HS256 JWT with an explicit `iat` Unix timestamp (useful for deterministic tests).
    pub fn issue_at(
        &self,
        user_id: Uuid,
        now_unix: i64,
        ttl_seconds: u64,
    ) -> Result<String, CryptoError> {
        let ttl_i64 = i64::try_from(ttl_seconds).map_err(|_| CryptoError::TokenError)?;
        let exp = now_unix
            .checked_add(ttl_i64)
            .ok_or(CryptoError::TokenError)?;

        let claims = JwtClaims {
            sub: user_id,
            jti: Uuid::new_v4(),
            iat: now_unix,
            exp,
        };

        self.sign_claims(&claims)
    }

    /// Verifies an HS256 JWT signature, algorithm header, and expiration against current UTC time.
    pub fn verify(&self, token: &str) -> Result<JwtClaims, CryptoError> {
        let now = OffsetDateTime::now_utc().unix_timestamp();
        self.verify_at(token, now)
    }

    /// Verifies an HS256 JWT against an explicit Unix timestamp.
    pub fn verify_at(&self, token: &str, now_unix: i64) -> Result<JwtClaims, CryptoError> {
        let mut segments = token.split('.');
        let header_b64 = segments.next().ok_or(CryptoError::TokenError)?;
        let payload_b64 = segments.next().ok_or(CryptoError::TokenError)?;
        let signature_b64 = segments.next().ok_or(CryptoError::TokenError)?;
        if segments.next().is_some()
            || header_b64.is_empty()
            || payload_b64.is_empty()
            || signature_b64.is_empty()
        {
            return Err(CryptoError::TokenError);
        }

        let header_bytes = URL_SAFE_NO_PAD
            .decode(header_b64)
            .map_err(|_| CryptoError::TokenError)?;
        let header: JwtHeader =
            serde_json::from_slice(&header_bytes).map_err(|_| CryptoError::TokenError)?;

        if header.alg != HEADER_ALG_HS256 {
            return Err(CryptoError::TokenError);
        }
        if let Some(ref typ) = header.typ
            && typ != HEADER_TYP_JWT
        {
            return Err(CryptoError::TokenError);
        }

        let provided_sig = URL_SAFE_NO_PAD
            .decode(signature_b64)
            .map_err(|_| CryptoError::TokenError)?;
        let signing_input = format!("{header_b64}.{payload_b64}");
        let expected_sig = self.compute_mac(signing_input.as_bytes())?;

        if !constant_time_eq(&expected_sig, &provided_sig) {
            return Err(CryptoError::TokenError);
        }

        let payload_bytes = URL_SAFE_NO_PAD
            .decode(payload_b64)
            .map_err(|_| CryptoError::TokenError)?;
        let claims: JwtClaims =
            serde_json::from_slice(&payload_bytes).map_err(|_| CryptoError::TokenError)?;

        if claims.exp <= now_unix {
            return Err(CryptoError::TokenError);
        }

        Ok(claims)
    }

    fn sign_claims(&self, claims: &JwtClaims) -> Result<String, CryptoError> {
        let header = JwtHeader {
            alg: HEADER_ALG_HS256.to_owned(),
            typ: Some(HEADER_TYP_JWT.to_owned()),
        };

        let header_json = serde_json::to_vec(&header).map_err(|_| CryptoError::TokenError)?;
        let payload_json = serde_json::to_vec(claims).map_err(|_| CryptoError::TokenError)?;

        let header_b64 = URL_SAFE_NO_PAD.encode(header_json);
        let payload_b64 = URL_SAFE_NO_PAD.encode(payload_json);
        let signing_input = format!("{header_b64}.{payload_b64}");

        let signature = self.compute_mac(signing_input.as_bytes())?;
        let signature_b64 = URL_SAFE_NO_PAD.encode(signature);

        Ok(format!("{signing_input}.{signature_b64}"))
    }

    fn compute_mac(&self, input: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let mut mac =
            HmacSha256::new_from_slice(&self.secret).map_err(|_| CryptoError::TokenError)?;
        mac.update(input);
        Ok(mac.finalize().into_bytes().to_vec())
    }
}
