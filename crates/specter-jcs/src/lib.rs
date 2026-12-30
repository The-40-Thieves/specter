//! RFC 8785 JSON Canonicalization Scheme (JCS) and content-addressed SHA-256 digests.
//!
//! Core parser and canonicalizer ported from `The-40-Thieves/caravanserai` (`crates/jcs`,
//! Apache-2.0) so Rust and TypeScript produce byte-identical hashes across Specter.

#![forbid(unsafe_code)]

#[allow(clippy::all, missing_debug_implementations)]
mod jcs_number;
#[allow(clippy::all, missing_debug_implementations)]
mod jcs_rfc8785;
#[cfg(test)]
mod jcs_tests;

pub use jcs_rfc8785::{
    Bounded, MAX_DEPTH, MAX_SAFE_INTEGER, Refusal, Value as JcsValue, canonicalize, check_plain,
    parse, parse_bounded, parse_plain, parse_plain_within,
};

use sha2::{Digest, Sha256};

#[derive(Debug, thiserror::Error)]
pub enum JcsError {
    #[error("JSON serialization failed: {0}")]
    Serialize(#[from] serde_json::Error),
    #[error("non-canonical / invalid plain JSON: {0}")]
    Plain(#[from] Refusal),
}

/// Produce canonical RFC 8785 UTF-8 JSON bytes for any `serde_json::Value`.
pub fn canonicalize_serde(value: &serde_json::Value) -> Result<String, JcsError> {
    let raw = serde_json::to_vec(value)?;
    let parsed = parse(&raw)?;
    Ok(canonicalize(&parsed)?)
}

/// Compute lowercase hex SHA-256 over the canonical RFC 8785 representation of `value`.
pub fn canonical_sha256_hex(value: &serde_json::Value) -> Result<String, JcsError> {
    let canon = canonicalize_serde(value)?;
    let digest = Sha256::digest(canon.as_bytes());
    Ok(hex::encode(digest))
}

/// Compute lowercase hex SHA-256 over raw UTF-8 text.
#[must_use]
pub fn sha256_hex_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex::encode(digest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn key_order_does_not_change_digest() {
        let a = json!({"b": 1, "a": {"z": true, "m": [3, 2, 1]}});
        let b = json!({"a": {"m": [3, 2, 1], "z": true}, "b": 1});
        assert_eq!(
            canonicalize_serde(&a).unwrap(),
            canonicalize_serde(&b).unwrap()
        );
        assert_eq!(
            canonical_sha256_hex(&a).unwrap(),
            canonical_sha256_hex(&b).unwrap()
        );
    }

    #[test]
    fn negative_zero_normalizes() {
        let a = json!({"n": -0.0});
        let b = json!({"n": 0});
        assert_eq!(canonicalize_serde(&a).unwrap(), r#"{"n":0}"#);
        assert_eq!(canonicalize_serde(&b).unwrap(), r#"{"n":0}"#);
    }
}
