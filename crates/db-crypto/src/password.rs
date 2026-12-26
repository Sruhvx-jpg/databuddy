use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{
    Error as PasswordHashError, PasswordHasher as _, PasswordVerifier as _,
};
use argon2::{Algorithm, Argon2, Params, Version};

use crate::{CryptoError, PasswordHasher};

const SALT_LEN: usize = 16;

/// Argon2id password hasher emitting and verifying PHC-formatted strings.
#[derive(Debug, Clone)]
pub struct Argon2PasswordHasher {
    params: Params,
}

impl Default for Argon2PasswordHasher {
    fn default() -> Self {
        Self::new()
    }
}

impl Argon2PasswordHasher {
    /// Creates an Argon2id hasher with secure production defaults (`Params::default()`).
    #[must_use]
    pub fn new() -> Self {
        Self {
            params: Params::default(),
        }
    }

    /// Creates an Argon2id hasher with explicit cost parameters (useful for fast tests).
    pub fn new_with_params(m_cost: u32, t_cost: u32, p_cost: u32) -> Result<Self, CryptoError> {
        let params =
            Params::new(m_cost, t_cost, p_cost, None).map_err(|_| CryptoError::PasswordError)?;
        Ok(Self { params })
    }

    fn build_argon2(&self) -> Argon2<'static> {
        Argon2::new(Algorithm::Argon2id, Version::V0x13, self.params.clone())
    }
}

impl PasswordHasher for Argon2PasswordHasher {
    fn hash_password(&self, password: &str) -> Result<String, CryptoError> {
        let mut salt = [0_u8; SALT_LEN];
        getrandom::fill(&mut salt).map_err(|_| CryptoError::PasswordError)?;

        let argon2 = self.build_argon2();
        let phc = argon2
            .hash_password_with_salt(password.as_bytes(), &salt)
            .map_err(|_| CryptoError::PasswordError)?;
        Ok(phc.to_string())
    }

    fn verify_password(&self, password: &str, hash: &str) -> Result<bool, CryptoError> {
        let parsed = PasswordHash::new(hash).map_err(|_| CryptoError::PasswordError)?;
        if parsed.algorithm.as_str() != Algorithm::Argon2id.as_str() {
            return Err(CryptoError::PasswordError);
        }

        let argon2 = Argon2::default();
        match argon2.verify_password(password.as_bytes(), &parsed) {
            Ok(()) => Ok(true),
            Err(PasswordHashError::PasswordInvalid) => Ok(false),
            Err(_) => Err(CryptoError::PasswordError),
        }
    }
}
