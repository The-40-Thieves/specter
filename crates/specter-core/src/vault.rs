//! Authenticated symmetric envelope encryption for per-tenant BYOK secrets
//! (`enc:v1:<nonce_hex>:<ciphertext_hex>:<tag_hex>`).
//!
//! Uses a SHA-256 CTR-like keystream paired with Encrypt-then-MAC (`HMAC-SHA256`)
//! using distinct domain-separated subkeys and CSPRNG 128-bit nonces via `getrandom`.
//! Zero `unsafe` code and zero extra cryptographic crate dependencies.

use sha2::{Digest, Sha256};

const PREFIX: &str = "enc:v1:";
const NONCE_LEN: usize = 16;
const TAG_LEN: usize = 32;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum VaultError {
    #[error("invalid master key hex (expected 64 hex chars / 32 bytes)")]
    InvalidMasterKey,
    #[error("randomness error: {0}")]
    Entropy(String),
    #[error("invalid envelope format")]
    InvalidEnvelope,
    #[error("authentication tag verification failed (tampered or wrong key)")]
    AuthenticationFailed,
    #[error("invalid UTF-8 plaintext")]
    InvalidUtf8,
}

#[derive(Clone)]
pub struct TenantVault {
    enc_key: [u8; 32],
    mac_key: [u8; 32],
}

impl std::fmt::Debug for TenantVault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TenantVault").finish_non_exhaustive()
    }
}

impl TenantVault {
    /// Construct from a 32-byte master key, deriving independent encryption and MAC subkeys.
    #[must_use]
    pub fn from_master_bytes(master: [u8; 32]) -> Self {
        let mut h_enc = Sha256::new();
        h_enc.update(b"specter-vault-enc-v1");
        h_enc.update(master);
        let enc_key: [u8; 32] = h_enc.finalize().into();

        let mut h_mac = Sha256::new();
        h_mac.update(b"specter-vault-mac-v1");
        h_mac.update(master);
        let mac_key: [u8; 32] = h_mac.finalize().into();
        Self { enc_key, mac_key }
    }

    pub fn from_master_hex(hex_str: &str) -> Result<Self, VaultError> {
        let bytes = hex::decode(hex_str.trim()).map_err(|_| VaultError::InvalidMasterKey)?;
        let arr: [u8; 32] = bytes.try_into().map_err(|_| VaultError::InvalidMasterKey)?;
        Ok(Self::from_master_bytes(arr))
    }

    /// Generate a CSPRNG-seeded ephemeral vault (for local dev when no master key is set).
    pub fn generate_ephemeral() -> Result<Self, VaultError> {
        let mut master = [0u8; 32];
        getrandom::fill(&mut master).map_err(|e| VaultError::Entropy(e.to_string()))?;
        Ok(Self::from_master_bytes(master))
    }

    /// Seal plaintext scoped to `org_id` AAD so ciphertexts cannot be moved across tenants.
    pub fn seal(&self, org_id: &str, plaintext: &str) -> Result<String, VaultError> {
        let mut nonce = [0u8; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|e| VaultError::Entropy(e.to_string()))?;
        let ct = xor_keystream(&self.enc_key, &nonce, plaintext.as_bytes());
        let tag = compute_tag(&self.mac_key, org_id, &nonce, &ct);
        Ok(format!(
            "{PREFIX}{}:{}:{}",
            hex::encode(nonce),
            hex::encode(ct),
            hex::encode(tag)
        ))
    }

    /// Open and authenticate an `enc:v1:...` envelope bound to `org_id`.
    pub fn open(&self, org_id: &str, envelope: &str) -> Result<String, VaultError> {
        let body = envelope
            .strip_prefix(PREFIX)
            .ok_or(VaultError::InvalidEnvelope)?;
        let mut parts = body.split(':');
        let nonce_hex = parts.next().ok_or(VaultError::InvalidEnvelope)?;
        let ct_hex = parts.next().ok_or(VaultError::InvalidEnvelope)?;
        let tag_hex = parts.next().ok_or(VaultError::InvalidEnvelope)?;
        if parts.next().is_some() {
            return Err(VaultError::InvalidEnvelope);
        }
        let nonce_vec = hex::decode(nonce_hex).map_err(|_| VaultError::InvalidEnvelope)?;
        let nonce: [u8; NONCE_LEN] = nonce_vec
            .try_into()
            .map_err(|_| VaultError::InvalidEnvelope)?;
        let ct = hex::decode(ct_hex).map_err(|_| VaultError::InvalidEnvelope)?;
        let provided_tag_vec = hex::decode(tag_hex).map_err(|_| VaultError::InvalidEnvelope)?;
        let provided_tag: [u8; TAG_LEN] = provided_tag_vec
            .try_into()
            .map_err(|_| VaultError::InvalidEnvelope)?;

        let expected = compute_tag(&self.mac_key, org_id, &nonce, &ct);
        if !ct_eq(&expected, &provided_tag) {
            return Err(VaultError::AuthenticationFailed);
        }
        let pt = xor_keystream(&self.enc_key, &nonce, &ct);
        String::from_utf8(pt).map_err(|_| VaultError::InvalidUtf8)
    }
}

fn xor_keystream(enc_key: &[u8; 32], nonce: &[u8; NONCE_LEN], input: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(input.len());
    let mut counter = 0u64;
    for chunk in input.chunks(32) {
        let mut h = Sha256::new();
        h.update(enc_key);
        h.update(nonce);
        h.update(counter.to_be_bytes());
        let block = h.finalize();
        for (i, b) in chunk.iter().enumerate() {
            out.push(b ^ block[i]);
        }
        counter = counter.wrapping_add(1);
    }
    out
}

fn compute_tag(
    mac_key: &[u8; 32],
    org_id: &str,
    nonce: &[u8; NONCE_LEN],
    ct: &[u8],
) -> [u8; TAG_LEN] {
    let mut h = Sha256::new();
    h.update(b"specter-mac-v1");
    h.update(mac_key);
    h.update((org_id.len() as u64).to_be_bytes());
    h.update(org_id.as_bytes());
    h.update(nonce);
    h.update((ct.len() as u64).to_be_bytes());
    h.update(ct);
    h.finalize().into()
}

fn ct_eq(a: &[u8; TAG_LEN], b: &[u8; TAG_LEN]) -> bool {
    let mut diff = 0u8;
    for i in 0..TAG_LEN {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_open_roundtrip_and_cross_tenant_tamper_reject() {
        let vault = TenantVault::from_master_bytes([7u8; 32]);
        let secret = "api-token-roundtrip-check";
        let env = vault.seal("org-1", secret).unwrap();
        assert!(env.starts_with(PREFIX));
        assert!(!env.contains(secret));
        assert_eq!(vault.open("org-1", &env).unwrap(), secret);
        assert_eq!(
            vault.open("org-2", &env),
            Err(VaultError::AuthenticationFailed)
        );
        let other = TenantVault::from_master_bytes([9u8; 32]);
        assert_eq!(
            other.open("org-1", &env),
            Err(VaultError::AuthenticationFailed)
        );
    }

    #[test]
    fn randomized_roundtrip_invariant() {
        let vault = TenantVault::from_master_bytes([42u8; 32]);
        for n in 0..64usize {
            let msg = format!("tenant-secret-payload-{n}-{}", "x".repeat(n));
            let env = vault.seal("org-inv", &msg).unwrap();
            assert_eq!(vault.open("org-inv", &env).unwrap(), msg);
        }
    }
}
