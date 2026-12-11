use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine};
use hmac::{Hmac, Mac};
use rand::RngCore;
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::{config::SecretMasterKey, error::AppError};

const ENVELOPE_VERSION: u8 = 1;
const NONCE_LEN: usize = 12;
const ENC_STRING_PREFIX: &str = "enc:v1:";
const VAULT_EXPORT_MAGIC: &[u8; 8] = b"OTDBVLT1";
pub const PBKDF2_ITERATIONS: u32 = 600_000;
pub const SALT_LEN: usize = 16;

type HmacSha256 = Hmac<Sha256>;

/// AES-256-GCM credential vault encrypting passwords, SSH keys, and passphrases at rest.
/// Binary format: `[version: 1B || nonce: 12B || ciphertext || gcm_tag: 16B]`.
#[derive(Clone)]
pub struct CredentialVault {
    cipher: Aes256Gcm,
}

impl CredentialVault {
    pub fn new(master_key: &SecretMasterKey) -> Self {
        Self::from_raw_bytes(master_key.as_bytes())
    }

    pub fn from_raw_bytes(key: &[u8; 32]) -> Self {
        let cipher = Aes256Gcm::new_from_slice(key).expect("key is guaranteed 32 bytes");
        Self { cipher }
    }

    /// Encrypts plaintext using a fresh 96-bit CSPRNG nonce.
    pub fn encrypt(&self, plaintext: &[u8]) -> Result<Vec<u8>, AppError> {
        let mut nonce_bytes = [0u8; NONCE_LEN];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);

        let ciphertext = self
            .cipher
            .encrypt(nonce, plaintext)
            .map_err(|e| AppError::Crypto(format!("encryption failed: {e}")))?;

        let mut out = Vec::with_capacity(1 + NONCE_LEN + ciphertext.len());
        out.push(ENVELOPE_VERSION);
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    /// Decrypts a versioned AES-256-GCM envelope into a zeroizing buffer.
    pub fn decrypt(&self, blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, AppError> {
        if blob.len() < 1 + NONCE_LEN + 16 {
            return Err(AppError::Crypto("encrypted blob is truncated".into()));
        }
        if blob[0] != ENVELOPE_VERSION {
            return Err(AppError::Crypto(format!(
                "unsupported credential envelope version: {}",
                blob[0]
            )));
        }

        let nonce = Nonce::from_slice(&blob[1..1 + NONCE_LEN]);
        let ciphertext = &blob[1 + NONCE_LEN..];

        let plaintext = self.cipher.decrypt(nonce, ciphertext).map_err(|_| {
            AppError::Crypto("decryption failed or authentication tag invalid".into())
        })?;

        Ok(Zeroizing::new(plaintext))
    }

    pub fn decrypt_utf8(&self, blob: &[u8]) -> Result<Zeroizing<String>, AppError> {
        let raw = self.decrypt(blob)?;
        let s = String::from_utf8(raw.to_vec())
            .map_err(|_| AppError::Crypto("decrypted secret is not valid UTF-8".into()))?;
        Ok(Zeroizing::new(s))
    }

    /// Encrypts a UTF-8 string and encodes it as `"enc:v1:<base64>"` for TEXT column storage.
    pub fn encrypt_string_b64(&self, plaintext: &str) -> Result<String, AppError> {
        if plaintext.starts_with(ENC_STRING_PREFIX) {
            return Ok(plaintext.to_string());
        }
        let encrypted = self.encrypt(plaintext.as_bytes())?;
        Ok(format!(
            "{ENC_STRING_PREFIX}{}",
            BASE64_STANDARD.encode(encrypted)
        ))
    }

    /// Decrypts an `"enc:v1:<base64>"` string, or passes through legacy unencrypted strings.
    pub fn decrypt_string_b64(&self, stored: &str) -> Result<String, AppError> {
        let Some(b64) = stored.strip_prefix(ENC_STRING_PREFIX) else {
            return Ok(stored.to_string());
        };
        let blob = BASE64_STANDARD
            .decode(b64)
            .map_err(|_| AppError::Crypto("invalid base64 in encrypted metadata field".into()))?;
        let decrypted = self.decrypt_utf8(&blob)?;
        Ok(decrypted.to_string())
    }
}

/// Generates a random 16-byte CSPRNG salt.
pub fn generate_salt() -> [u8; SALT_LEN] {
    let mut salt = [0u8; SALT_LEN];
    rand::thread_rng().fill_bytes(&mut salt);
    salt
}

/// Generates a random 256-bit Data Encryption Key (DEK).
pub fn generate_dek() -> Zeroizing<[u8; 32]> {
    let mut dek = Zeroizing::new([0u8; 32]);
    rand::thread_rng().fill_bytes(&mut *dek);
    dek
}

/// Derives a 256-bit Key Encryption Key (KEK) using PBKDF2-HMAC-SHA256 (RFC 8018).
pub fn derive_kek_pbkdf2(pin: &str, salt: &[u8], iterations: u32) -> Zeroizing<[u8; 32]> {
    let mut block_input = Vec::with_capacity(salt.len() + 4);
    block_input.extend_from_slice(salt);
    block_input.extend_from_slice(&1u32.to_be_bytes());

    let base_mac =
        <HmacSha256 as Mac>::new_from_slice(pin.as_bytes()).expect("HMAC accepts any key length");
    let mut mac = base_mac.clone();
    mac.update(&block_input);
    let mut u = mac.finalize().into_bytes();
    let mut result = Zeroizing::new([0u8; 32]);
    result.copy_from_slice(&u);

    for _ in 1..iterations {
        let mut iter_mac = base_mac.clone();
        iter_mac.update(&u);
        u = iter_mac.finalize().into_bytes();
        for (dst, src) in result.iter_mut().zip(u.iter()) {
            *dst ^= *src;
        }
    }

    result
}

/// Computes a 32-byte verifier tag from a derived KEK for constant-time PIN verification.
pub fn compute_pin_verifier(kek: &[u8; 32]) -> [u8; 32] {
    let mut mac = <HmacSha256 as Mac>::new_from_slice(kek).expect("HMAC accepts 32-byte key");
    mac.update(b"otdb-pin-verifier-v1");
    let tag = mac.finalize().into_bytes();
    let mut out = [0u8; 32];
    out.copy_from_slice(&tag);
    out
}

/// Constant-time equality check for 32-byte verifiers.
pub fn verify_pin_tag(expected: &[u8], actual: &[u8; 32]) -> bool {
    if expected.len() != 32 {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in expected.iter().zip(actual.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

/// Wraps a 32-byte DEK using the KEK with AES-256-GCM.
pub fn wrap_dek(kek: &[u8; 32], dek: &[u8; 32]) -> Result<Vec<u8>, AppError> {
    let wrapper = CredentialVault::from_raw_bytes(kek);
    wrapper.encrypt(dek)
}

/// Unwraps a 32-byte DEK using the KEK with AES-256-GCM.
pub fn unwrap_dek(kek: &[u8; 32], wrapped: &[u8]) -> Result<Zeroizing<[u8; 32]>, AppError> {
    let wrapper = CredentialVault::from_raw_bytes(kek);
    let raw = wrapper.decrypt(wrapped)?;
    if raw.len() != 32 {
        return Err(AppError::Crypto("unwrapped DEK has invalid length".into()));
    }
    let mut dek = Zeroizing::new([0u8; 32]);
    dek.copy_from_slice(&raw);
    Ok(dek)
}

/// Encrypts a `.otdb-vault` export payload using a user-supplied Backup Passphrase.
/// Format: `["OTDBVLT1" (8B) || salt (16B) || envelope(version + nonce + ciphertext + tag)]`.
pub fn encrypt_vault_export(passphrase: &str, plaintext_json: &[u8]) -> Result<Vec<u8>, AppError> {
    let salt = generate_salt();
    let key = derive_kek_pbkdf2(passphrase, &salt, PBKDF2_ITERATIONS);
    let vault = CredentialVault::from_raw_bytes(&key);
    let envelope = vault.encrypt(plaintext_json)?;

    let mut out = Vec::with_capacity(VAULT_EXPORT_MAGIC.len() + SALT_LEN + envelope.len());
    out.extend_from_slice(VAULT_EXPORT_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&envelope);
    Ok(out)
}

/// Decrypts a `.otdb-vault` export payload using the Backup Passphrase.
pub fn decrypt_vault_export(passphrase: &str, blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, AppError> {
    let header_len = VAULT_EXPORT_MAGIC.len() + SALT_LEN;
    if blob.len() < header_len + 1 + NONCE_LEN + 16 {
        return Err(AppError::Validation(
            "Invalid or truncated .otdb-vault backup file".into(),
        ));
    }
    if &blob[..VAULT_EXPORT_MAGIC.len()] != VAULT_EXPORT_MAGIC {
        return Err(AppError::Validation(
            "Unrecognized .otdb-vault file format".into(),
        ));
    }
    let salt = &blob[VAULT_EXPORT_MAGIC.len()..header_len];
    let envelope = &blob[header_len..];
    let key = derive_kek_pbkdf2(passphrase, salt, PBKDF2_ITERATIONS);
    let vault = CredentialVault::from_raw_bytes(&key);
    vault.decrypt(envelope).map_err(|_| {
        AppError::Unauthorized("Incorrect backup passphrase or corrupted .otdb-vault file".into())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_tamper_detection() {
        let key = SecretMasterKey::from_raw(
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        )
        .unwrap();
        let vault = CredentialVault::new(&key);

        let ct1 = vault.encrypt(b"super-secret-db-pass").unwrap();
        let ct2 = vault.encrypt(b"super-secret-db-pass").unwrap();
        assert_ne!(
            ct1, ct2,
            "unique random nonces must produce distinct ciphertexts"
        );

        let pt = vault.decrypt_utf8(&ct1).unwrap();
        assert_eq!(pt.as_str(), "super-secret-db-pass");

        let mut tampered = ct1.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xFF;
        assert!(
            vault.decrypt(&tampered).is_err(),
            "tampered tag must fail authentication"
        );
    }
}
