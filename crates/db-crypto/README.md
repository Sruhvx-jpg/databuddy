# `db-crypto`

## Overview

`db-crypto` provides pure-Rust cryptographic primitives and Server-Side Request Forgery (an attack that forces a server to connect to internal addresses) checks for Databuddy. It sits below the HTTP and database layers to protect passwords, credentials, tokens, digests, and network targets.

## Features

### Cargo Features

None (all capabilities are compiled by default).

### Functional Capabilities

- **Password hash support**: Computes and verifies Argon2id (a memory-hard password algorithm) digests with 16-byte random salts in Password Hash Competition string format.
- **Authenticated credential encryption**: Encrypts and decrypts secrets with AES-256-GCM (an authenticated cipher) and fresh 96-bit nonces (unique values used once per encryption).
- **Context bind helper**: Builds additional authenticated data (unencrypted context bytes verified by the cipher tag) bound to `user_id` and `connection_id`.
- **Token issuance and verification**: Issues and verifies RFC 7519 HS256 JSON Web Tokens with strict header, signature, and expiration checks.
- **Digest and constant-time checks**: Computes lowercase SHA-256 hexadecimal digests and performs constant-time byte slice comparisons.
- **Post-DNS endpoint checks**: Validates URL schemes, literal IP addresses, and DNS resolution results against private, loopback, link-local, multicast, and reserved ranges.

## Prerequisites

- **Rust toolchain**: Requires Rust `1.95` or newer with the `2024` edition.
- **Key material**: `Aes256GcmCipher` requires a 32-byte key. `JwtService` requires a non-empty secret byte vector.

## Example Usage

```rust
use uuid::Uuid;
use db_crypto::{
    build_connection_aad, constant_time_eq, sha256_hex, Aes256GcmCipher, Argon2PasswordHasher,
    CryptoError, JwtService, PasswordHasher, SecretCipher, SsrfValidator,
};

fn main() -> Result<(), CryptoError> {
    // 1. Hash and verify a user password with Argon2id.
    let hasher = Argon2PasswordHasher::new();
    let hash = hasher.hash_password("correct-horse-battery-staple")?;
    assert!(hasher.verify_password("correct-horse-battery-staple", &hash)?);

    // 2. Encrypt a connection secret bound to user_id and connection_id AAD.
    let cipher = Aes256GcmCipher::new([0x42_u8; 32]);
    let user_id = Uuid::new_v4();
    let conn_id = Uuid::new_v4();
    let aad = build_connection_aad(user_id, conn_id);
    let encrypted = cipher.encrypt(b"postgres://user:pass@db.example.com:5432/app", &aad)?;
    let decrypted = cipher.decrypt_zeroizing(&encrypted, &aad)?;
    assert_eq!(decrypted.as_slice(), b"postgres://user:pass@db.example.com:5432/app");

    // 3. Issue and verify an HS256 JWT.
    let jwt = JwtService::new(b"super-secret-signing-key-32bytes!".to_vec())?;
    let token = jwt.issue(user_id, 3600)?;
    let claims = jwt.verify(&token)?;
    assert_eq!(claims.sub, user_id);

    // 4. Validate an external endpoint against SSRF rules.
    let validator = SsrfValidator::new(false);
    validator.validate_host("1.1.1.1")?;
    assert!(validator.validate_host("169.254.169.254").is_err());

    // 5. Compare secrets in constant time and compute SHA-256 digests.
    assert!(constant_time_eq(b"digest-a", b"digest-a"));
    assert_eq!(sha256_hex(b"abc").len(), 64);
    Ok(())
}
```

## Public API Reference

### Traits and Core Structs

| Symbol                 | Role                                       | Key Methods or Fields                                                                                             |
| :--------------------- | :----------------------------------------- | :---------------------------------------------------------------------------------------------------------------- |
| `PasswordHasher`       | Password hash trait (`Send + Sync`)        | `hash_password()`, `verify_password()`                                                                            |
| `Argon2PasswordHasher` | Argon2id implementation                    | `new()`, `new_with_params(m_cost, t_cost, p_cost)`                                                                |
| `SecretCipher`         | Authenticated cipher trait (`Send + Sync`) | `encrypt()`, `decrypt()`                                                                                          |
| `Aes256GcmCipher`      | Auto-zeroed AES-256-GCM cipher             | `new()`, `from_slice()`, `from_hex()`, `decrypt_zeroizing()`                                                      |
| `EncryptedPayload`     | Nonce and ciphertext bundle                | `nonce: [u8; 12]`, `ciphertext: Vec<u8>`                                                                          |
| `JwtService`           | HS256 JWT issuer and verifier              | `new()`, `issue()`, `issue_at()`, `verify()`, `verify_at()`                                                       |
| `JwtClaims`            | Token payload claims                       | `sub: Uuid`, `jti: Uuid`, `iat: i64`, `exp: i64`                                                                  |
| `EndpointValidator`    | Host validation trait (`Send + Sync`)      | `validate_host(&self, host: &str)`                                                                                |
| `SsrfValidator`        | Post-DNS IP and URL validator              | `new(allow_private_endpoints)`, `allow_private_endpoints()`, `validate_url()`, `validate_ip()`, `validate_host()` |

### Helper Functions

| Function               | Signature                                           | Purpose                                                                     |
| :--------------------- | :-------------------------------------------------- | :-------------------------------------------------------------------------- |
| `build_connection_aad` | `fn(user_id: Uuid, connection_id: Uuid) -> Vec<u8>` | Builds canonical `"databuddy:conn:{user_id}:{connection_id}"` context bytes |
| `constant_time_eq`     | `fn(a: &[u8], b: &[u8]) -> bool`                    | Constant-time equality check via `subtle::ConstantTimeEq`                   |
| `sha256_hex`           | `fn(bytes: &[u8]) -> String`                        | Lowercase hexadecimal SHA-256 digest                                        |

### Error Reference (`CryptoError`)

| Variant                            | Trigger Condition                                                                                      |
| :--------------------------------- | :----------------------------------------------------------------------------------------------------- |
| `CryptoError::PasswordError`       | Random salt generation fails, digest syntax fails, or algorithm is not `argon2id`.                     |
| `CryptoError::CipherError`         | Key length is not 32 bytes, nonce generation fails, or tag verification fails.                         |
| `CryptoError::TokenError`          | Secret is empty, token format is invalid, `alg` is not `HS256`, signature fails, or `exp <= now_unix`. |
| `CryptoError::SsrfBlocked(String)` | Scheme is disallowed, DNS fails, or target resolves to a blocked IP range.                             |

## Security and Safety Guarantees

- **Zero unsafe code**: The crate sets `#![forbid(unsafe_code)]` and inherits workspace Clippy denials against `unwrap`, `expect`, and `panic`.
- **Automatic key zeroization**: `Aes256GcmCipher` and `JwtService` store key bytes in `Zeroizing` wrappers so memory clears on drop, and `Debug` prints `[REDACTED]`.
- **Algorithm confusion protection**: `JwtService::verify_at` rejects tokens whose header `alg` is not `HS256` (such as `alg: "none"`) and rejects non-`JWT` `typ` values.
- **Cross-tenant ciphertext lock**: `build_connection_aad(user_id, connection_id)` ties encrypted connection secrets to one owner and connection so mismatched context bytes fail decryption.
- **IPv4-mapped IPv6 blocklist**: `SsrfValidator` unwraps `::ffff:0:0/96` and IPv4-compatible IPv6 addresses before range checks so callers cannot bypass IPv4 filters.
- **Allowed URL schemes**: `SsrfValidator::validate_url` permits only `http`, `https`, `postgres`, `postgresql`, and `mysql`. `validate_host` resolves DNS and checks every returned IP when `allow_private_endpoints` is `false`.
