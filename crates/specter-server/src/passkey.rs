//! WebAuthn / Passkey HITL gate assertion verification.
//!
//! Issues CSPRNG single-use challenges bound to `(artifact_id, content_sha256)` and
//! verifies Ed25519 assertions over `authenticatorData || SHA-256(clientDataJSON)`.

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasskeyAssertionPayload {
    pub challenge_id: String,
    pub credential_id: String,
    /// Base64url-encoded authenticatorData bytes (at least 37 bytes per WebAuthn spec).
    pub authenticator_data_b64: String,
    /// Base64url-encoded clientDataJSON bytes containing `type: "webauthn.get"` and `challenge`.
    pub client_data_json_b64: String,
    /// Base64url-encoded 64-byte Ed25519 signature over `authData || sha256(clientDataJSON)`.
    pub signature_b64: String,
}

#[derive(Debug, Deserialize)]
struct ClientData {
    #[serde(rename = "type")]
    kind: String,
    challenge: String,
}

#[derive(Debug, thiserror::Error)]
pub enum PasskeyError {
    #[error("CSPRNG error: {0}")]
    Rng(String),
    #[error("invalid base64url encoding: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("invalid hex encoding: {0}")]
    Hex(#[from] hex::FromHexError),
    #[error("invalid clientDataJSON: {0}")]
    ClientData(String),
    #[error("WebAuthn assertion type must be 'webauthn.get'")]
    WrongType,
    #[error("challenge mismatch")]
    ChallengeMismatch,
    #[error("authenticatorData too short")]
    ShortAuthData,
    #[error("signature verification failed: {0}")]
    SignatureInvalid(String),
    #[error("sign counter regression detected (possible cloned authenticator)")]
    SignCountRegression,
}

/// Generate a 32-byte CSPRNG challenge encoded as base64url (no padding).
pub fn generate_challenge_b64() -> Result<String, PasskeyError> {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).map_err(|e| PasskeyError::Rng(e.to_string()))?;
    Ok(URL_SAFE_NO_PAD.encode(buf))
}

/// Strictly verify an Ed25519 WebAuthn assertion and return the updated `sign_count`.
pub fn verify_ed25519_assertion(
    expected_challenge_b64: &str,
    public_key_hex: &str,
    last_sign_count: i64,
    assertion: &PasskeyAssertionPayload,
) -> Result<i64, PasskeyError> {
    let client_bytes = URL_SAFE_NO_PAD.decode(&assertion.client_data_json_b64)?;
    let client: ClientData = serde_json::from_slice(&client_bytes)
        .map_err(|e| PasskeyError::ClientData(e.to_string()))?;
    if client.kind != "webauthn.get" {
        return Err(PasskeyError::WrongType);
    }
    if client.challenge != expected_challenge_b64 {
        return Err(PasskeyError::ChallengeMismatch);
    }

    let auth_data = URL_SAFE_NO_PAD.decode(&assertion.authenticator_data_b64)?;
    if auth_data.len() < 37 {
        return Err(PasskeyError::ShortAuthData);
    }
    let new_count =
        u32::from_be_bytes([auth_data[33], auth_data[34], auth_data[35], auth_data[36]]) as i64;
    if last_sign_count > 0 && new_count <= last_sign_count {
        return Err(PasskeyError::SignCountRegression);
    }

    let mut signed = Vec::with_capacity(auth_data.len() + 32);
    signed.extend_from_slice(&auth_data);
    signed.extend_from_slice(&Sha256::digest(&client_bytes));

    let pk_bytes: [u8; 32] = hex::decode(public_key_hex.trim())?
        .try_into()
        .map_err(|_| PasskeyError::SignatureInvalid("expected 32-byte Ed25519 pubkey".into()))?;
    let vk = VerifyingKey::from_bytes(&pk_bytes)
        .map_err(|e| PasskeyError::SignatureInvalid(e.to_string()))?;

    let sig_bytes: [u8; 64] = URL_SAFE_NO_PAD
        .decode(&assertion.signature_b64)?
        .try_into()
        .map_err(|_| PasskeyError::SignatureInvalid("expected 64-byte Ed25519 signature".into()))?;
    let sig = Signature::from_bytes(&sig_bytes);

    vk.verify_strict(&signed, &sig)
        .map_err(|e| PasskeyError::SignatureInvalid(e.to_string()))?;
    Ok(new_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn make_assertion(sk: &SigningKey, challenge: &str, count: u32) -> PasskeyAssertionPayload {
        let mut auth_data = vec![0u8; 33];
        auth_data[32] = 0x01; // UP flag
        auth_data.extend_from_slice(&count.to_be_bytes());
        let client_json = format!(r#"{{"type":"webauthn.get","challenge":"{challenge}"}}"#);
        let mut msg = auth_data.clone();
        msg.extend_from_slice(&Sha256::digest(client_json.as_bytes()));
        let sig = sk.sign(&msg);
        PasskeyAssertionPayload {
            challenge_id: "c1".into(),
            credential_id: "cred-1".into(),
            authenticator_data_b64: URL_SAFE_NO_PAD.encode(&auth_data),
            client_data_json_b64: URL_SAFE_NO_PAD.encode(client_json.as_bytes()),
            signature_b64: URL_SAFE_NO_PAD.encode(sig.to_bytes()),
        }
    }

    #[test]
    fn verifies_valid_passkey_assertion_and_rejects_replay_or_bad_challenge() {
        let sk = SigningKey::from_bytes(&[9u8; 32]);
        let pk_hex = hex::encode(sk.verifying_key().to_bytes());
        let ch = generate_challenge_b64().unwrap();
        let ok = make_assertion(&sk, &ch, 1);
        assert_eq!(verify_ed25519_assertion(&ch, &pk_hex, 0, &ok).unwrap(), 1);
        assert!(matches!(
            verify_ed25519_assertion(&ch, &pk_hex, 1, &ok),
            Err(PasskeyError::SignCountRegression)
        ));
        let wrong = make_assertion(&sk, "other-challenge", 2);
        assert!(matches!(
            verify_ed25519_assertion(&ch, &pk_hex, 0, &wrong),
            Err(PasskeyError::ChallengeMismatch)
        ));
    }
}
