//! Cryptographic provenance: Ed25519 signing, DSSE / in-toto v1 gate attestations,
//! and hash-chained immutable ledger verification.

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use chrono::{DateTime, Utc};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specter_jcs::{canonical_sha256_hex, canonicalize_serde, sha256_hex_bytes};
use uuid::Uuid;

pub const INTOTO_STATEMENT_TYPE: &str = "https://in-toto.io/Statement/v1";
pub const SPECTER_GATE_PREDICATE_TYPE: &str = "https://specter.dev/provenance/gate/v1";
pub const SPECTER_DELIVERY_PREDICATE_TYPE: &str = "https://specter.dev/provenance/delivery/v1";
pub const INTOTO_PAYLOAD_TYPE: &str = "application/vnd.in-toto+json";
pub const GENESIS_PREV_HASH: &str =
    "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Debug, thiserror::Error)]
pub enum ProvenanceError {
    #[error("invalid Ed25519 seed hex: {0}")]
    InvalidSeed(String),
    #[error("canonicalization error: {0}")]
    Jcs(#[from] specter_jcs::JcsError),
    #[error("base64 decode error: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("hex decode error: {0}")]
    Hex(#[from] hex::FromHexError),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("signature verification failed: {0}")]
    SignatureInvalid(String),
    #[error("no signatures present in DSSE envelope")]
    NoSignatures,
}

/// Ed25519 signer for DSSE provenance envelopes.
#[derive(Clone)]
pub struct Ed25519Signer {
    key_id: String,
    signing_key: SigningKey,
}

impl std::fmt::Debug for Ed25519Signer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ed25519Signer")
            .field("key_id", &self.key_id)
            .field("public_key_hex", &self.public_key_hex())
            .finish()
    }
}

impl Ed25519Signer {
    /// Generate a fresh CSPRNG-backed Ed25519 signing key.
    pub fn generate(key_id: impl Into<String>) -> Result<Self, ProvenanceError> {
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).map_err(|e| ProvenanceError::InvalidSeed(e.to_string()))?;
        Ok(Self::from_seed_bytes(key_id, seed))
    }

    #[must_use]
    pub fn from_seed_bytes(key_id: impl Into<String>, seed: [u8; 32]) -> Self {
        let signing_key = SigningKey::from_bytes(&seed);
        Self {
            key_id: key_id.into(),
            signing_key,
        }
    }

    pub fn from_seed_hex(key_id: impl Into<String>, seed_hex: &str) -> Result<Self, ProvenanceError> {
        let raw = hex::decode(seed_hex.trim())?;
        let seed: [u8; 32] = raw
            .try_into()
            .map_err(|_| ProvenanceError::InvalidSeed("expected exactly 32 bytes (64 hex chars)".into()))?;
        Ok(Self::from_seed_bytes(key_id, seed))
    }

    #[must_use]
    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    #[must_use]
    pub fn public_key_hex(&self) -> String {
        hex::encode(self.signing_key.verifying_key().to_bytes())
    }

    #[must_use]
    pub fn seed_hex(&self) -> String {
        hex::encode(self.signing_key.to_bytes())
    }

    #[must_use]
    pub fn sign_bytes(&self, msg: &[u8]) -> Signature {
        self.signing_key.sign(msg)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InTotoSubject {
    pub name: String,
    pub digest: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InTotoStatement {
    #[serde(rename = "_type")]
    pub statement_type: String,
    pub subject: Vec<InTotoSubject>,
    pub predicate_type: String,
    pub predicate: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DsseSignature {
    pub keyid: String,
    pub pubkey_hex: String,
    pub sig: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DsseEnvelope {
    pub payload_type: String,
    pub payload: String,
    pub signatures: Vec<DsseSignature>,
}

#[derive(Debug, Clone)]
pub struct GateAttestationInput {
    pub org_id: Uuid,
    pub project_id: Uuid,
    pub artifact_id: Uuid,
    pub stage: String,
    pub decision: String,
    pub content_sha256: String,
    pub actor_id: String,
    pub actor_role: String,
    pub policy_bundle_sha256: Option<String>,
    pub upstream_digests: Vec<String>,
    pub llm_invocation_digests: Vec<String>,
    pub rationale: String,
    pub hitl_method: Option<String>,
    pub decided_at: DateTime<Utc>,
}

#[derive(Debug, Clone)]
pub struct DeliveryAttestationInput {
    pub org_id: Uuid,
    pub project_id: Uuid,
    pub artifact_id: Option<Uuid>,
    pub story_id: String,
    pub agent_name: String,
    pub external_session_id: String,
    pub repo_ref: String,
    pub commit_sha: String,
    pub pr_url: Option<String>,
    pub files_touched: Vec<String>,
    pub recorded_by: String,
    pub recorded_at: DateTime<Utc>,
}

/// DSSE Pre-Authentication Encoding (PAE) per spec:
/// `DSSEv1 <len(type)> <type> <len(body)> <body>`
#[must_use]
pub fn dsse_pae(payload_type: &str, body: &[u8]) -> Vec<u8> {
    let mut out = format!("DSSEv1 {} {} {} ", payload_type.len(), payload_type, body.len())
        .into_bytes();
    out.extend_from_slice(body);
    out
}

/// Build and Ed25519-sign a DSSE envelope wrapping an in-toto v1 gate approval statement.
pub fn sign_gate_attestation(
    signer: &Ed25519Signer,
    input: &GateAttestationInput,
) -> Result<(DsseEnvelope, String), ProvenanceError> {
    let mut digest = std::collections::BTreeMap::new();
    digest.insert("sha256".to_string(), input.content_sha256.clone());

    let statement = json!({
        "_type": INTOTO_STATEMENT_TYPE,
        "subject": [{
            "name": format!("specter://orgs/{}/projects/{}/artifacts/{}", input.org_id, input.project_id, input.artifact_id),
            "digest": digest,
        }],
        "predicateType": SPECTER_GATE_PREDICATE_TYPE,
        "predicate": {
            "stage": input.stage,
            "decision": input.decision,
            "actorId": input.actor_id,
            "actorRole": input.actor_role,
            "policyBundleSha256": input.policy_bundle_sha256,
            "upstreamDigests": input.upstream_digests,
            "llmInvocationDigests": input.llm_invocation_digests,
            "rationale": input.rationale,
            "hitlMethod": input.hitl_method,
            "decidedAt": input.decided_at.to_rfc3339(),
        }
    });

    let canonical_payload = canonicalize_serde(&statement)?;
    let pae = dsse_pae(INTOTO_PAYLOAD_TYPE, canonical_payload.as_bytes());
    let sig = signer.sign_bytes(&pae);
    let sig_hex = hex::encode(sig.to_bytes());

    let envelope = DsseEnvelope {
        payload_type: INTOTO_PAYLOAD_TYPE.to_string(),
        payload: BASE64.encode(canonical_payload.as_bytes()),
        signatures: vec![DsseSignature {
            keyid: signer.key_id().to_string(),
            pubkey_hex: signer.public_key_hex(),
            sig: BASE64.encode(sig.to_bytes()),
        }],
    };
    Ok((envelope, sig_hex))
}

/// Build and Ed25519-sign a DSSE envelope linking an approved story and coding-agent
/// session to a concrete Git commit/PR and set of touched files.
pub fn sign_delivery_attestation(
    signer: &Ed25519Signer,
    input: &DeliveryAttestationInput,
) -> Result<(DsseEnvelope, String), ProvenanceError> {
    let mut digest = std::collections::BTreeMap::new();
    digest.insert("gitCommit".to_string(), input.commit_sha.clone());

    let statement = json!({
        "_type": INTOTO_STATEMENT_TYPE,
        "subject": [{
            "name": format!("git+{}@{}", input.repo_ref, input.commit_sha),
            "digest": digest,
        }],
        "predicateType": SPECTER_DELIVERY_PREDICATE_TYPE,
        "predicate": {
            "orgId": input.org_id.to_string(),
            "projectId": input.project_id.to_string(),
            "artifactId": input.artifact_id.map(|u| u.to_string()),
            "storyId": input.story_id,
            "agentName": input.agent_name,
            "externalSessionId": input.external_session_id,
            "repoRef": input.repo_ref,
            "commitSha": input.commit_sha,
            "prUrl": input.pr_url,
            "filesTouched": input.files_touched,
            "recordedBy": input.recorded_by,
            "recordedAt": input.recorded_at.to_rfc3339(),
        }
    });

    let canonical_payload = canonicalize_serde(&statement)?;
    let pae = dsse_pae(INTOTO_PAYLOAD_TYPE, canonical_payload.as_bytes());
    let sig = signer.sign_bytes(&pae);
    let sig_hex = hex::encode(sig.to_bytes());

    let envelope = DsseEnvelope {
        payload_type: INTOTO_PAYLOAD_TYPE.to_string(),
        payload: BASE64.encode(canonical_payload.as_bytes()),
        signatures: vec![DsseSignature {
            keyid: signer.key_id().to_string(),
            pubkey_hex: signer.public_key_hex(),
            sig: BASE64.encode(sig.to_bytes()),
        }],
    };
    Ok((envelope, sig_hex))
}

/// Strictly verify a DSSE envelope signature against the embedded (or expected) Ed25519 public key.
pub fn verify_dsse_envelope(
    envelope: &DsseEnvelope,
    expected_pubkey_hex: Option<&str>,
) -> Result<InTotoStatement, ProvenanceError> {
    let sig_entry = envelope
        .signatures
        .first()
        .ok_or(ProvenanceError::NoSignatures)?;

    if let Some(expected) = expected_pubkey_hex
        && !expected.eq_ignore_ascii_case(&sig_entry.pubkey_hex)
    {
        return Err(ProvenanceError::SignatureInvalid(
            "envelope public key does not match expected key".into(),
        ));
    }

    let pub_bytes: [u8; 32] = hex::decode(&sig_entry.pubkey_hex)?
        .try_into()
        .map_err(|_| ProvenanceError::SignatureInvalid("invalid Ed25519 pubkey length".into()))?;
    let verifying_key = VerifyingKey::from_bytes(&pub_bytes)
        .map_err(|e| ProvenanceError::SignatureInvalid(e.to_string()))?;

    let sig_bytes: [u8; 64] = BASE64
        .decode(&sig_entry.sig)?
        .try_into()
        .map_err(|_| ProvenanceError::SignatureInvalid("invalid Ed25519 signature length".into()))?;
    let signature = Signature::from_bytes(&sig_bytes);

    let payload_bytes = BASE64.decode(&envelope.payload)?;
    let pae = dsse_pae(&envelope.payload_type, &payload_bytes);

    verifying_key
        .verify_strict(&pae, &signature)
        .map_err(|e| ProvenanceError::SignatureInvalid(e.to_string()))?;

    let stmt: InTotoStatement = serde_json::from_slice(&payload_bytes)?;
    Ok(stmt)
}

/// Compute hash-chained audit ledger digest: `sha256(prev_hash || "|" || event_type || "|" || actor_id || "|" || jcs(payload))`.
pub fn compute_entry_hash(
    prev_hash: &str,
    event_type: &str,
    actor_id: &str,
    payload: &Value,
) -> Result<String, ProvenanceError> {
    let payload_digest = canonical_sha256_hex(payload)?;
    let material = format!("{prev_hash}|{event_type}|{actor_id}|{payload_digest}");
    Ok(sha256_hex_bytes(material.as_bytes()))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainEntryRef {
    pub seq: i64,
    pub event_type: String,
    pub actor_id: String,
    pub payload_json: Value,
    pub prev_hash: String,
    pub entry_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainVerificationReport {
    pub valid: bool,
    pub entries_checked: usize,
    pub head_hash: String,
    pub broken_at_seq: Option<i64>,
    pub reason: Option<String>,
}

/// Offline verification of a sequence of hash-chained audit ledger entries.
pub fn verify_ledger_chain(entries: &[ChainEntryRef]) -> Result<ChainVerificationReport, ProvenanceError> {
    let mut expected_prev = GENESIS_PREV_HASH.to_string();
    for entry in entries {
        if entry.prev_hash != expected_prev {
            let reason = format!(
                "prev_hash mismatch at seq {}: expected {}, got {}",
                entry.seq, expected_prev, entry.prev_hash
            );
            return Ok(ChainVerificationReport {
                valid: false,
                entries_checked: entries.len(),
                head_hash: expected_prev,
                broken_at_seq: Some(entry.seq),
                reason: Some(reason),
            });
        }
        let recomputed = compute_entry_hash(
            &entry.prev_hash,
            &entry.event_type,
            &entry.actor_id,
            &entry.payload_json,
        )?;
        if recomputed != entry.entry_hash {
            let reason = format!(
                "entry_hash mismatch at seq {}: expected {}, got {}",
                entry.seq, recomputed, entry.entry_hash
            );
            return Ok(ChainVerificationReport {
                valid: false,
                entries_checked: entries.len(),
                head_hash: expected_prev,
                broken_at_seq: Some(entry.seq),
                reason: Some(reason),
            });
        }
        expected_prev = entry.entry_hash.clone();
    }
    Ok(ChainVerificationReport {
        valid: true,
        entries_checked: entries.len(),
        head_hash: expected_prev,
        broken_at_seq: None,
        reason: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dsse_sign_verify_and_tamper_reject() {
        let signer = Ed25519Signer::from_seed_bytes("test-key", [7u8; 32]);
        let input = GateAttestationInput {
            org_id: Uuid::from_u128(1),
            project_id: Uuid::from_u128(2),
            artifact_id: Uuid::from_u128(3),
            stage: "architecture".into(),
            decision: "approved".into(),
            content_sha256: "abc123".into(),
            actor_id: "alice".into(),
            actor_role: "architect".into(),
            policy_bundle_sha256: Some("pol456".into()),
            upstream_digests: vec!["up1".into()],
            llm_invocation_digests: vec!["llm1".into()],
            rationale: "Option B meets RLS and latency targets".into(),
            hitl_method: None,
            decided_at: Utc::now(),
        };
        let (mut env, _sig) = sign_gate_attestation(&signer, &input).unwrap();
        let stmt = verify_dsse_envelope(&env, Some(&signer.public_key_hex())).unwrap();
        assert_eq!(stmt.predicate_type, SPECTER_GATE_PREDICATE_TYPE);

        // Tamper payload
        let mut raw = BASE64.decode(&env.payload).unwrap();
        raw.push(b' ');
        env.payload = BASE64.encode(&raw);
        assert!(verify_dsse_envelope(&env, None).is_err());
    }

    #[test]
    fn ledger_chain_detects_tampering() {
        let h1 = compute_entry_hash(GENESIS_PREV_HASH, "project.created", "owner", &json!({"a": 1})).unwrap();
        let h2 = compute_entry_hash(&h1, "gate.approved", "owner", &json!({"b": 2})).unwrap();
        let mut entries = vec![
            ChainEntryRef {
                seq: 1,
                event_type: "project.created".into(),
                actor_id: "owner".into(),
                payload_json: json!({"a": 1}),
                prev_hash: GENESIS_PREV_HASH.into(),
                entry_hash: h1,
            },
            ChainEntryRef {
                seq: 2,
                event_type: "gate.approved".into(),
                actor_id: "owner".into(),
                payload_json: json!({"b": 2}),
                prev_hash: entries_prev(&json!({})).unwrap_or_default(),
                entry_hash: h2,
            },
        ];
        entries[1].prev_hash = entries[0].entry_hash.clone();
        assert!(verify_ledger_chain(&entries).unwrap().valid);

        entries[0].payload_json = json!({"a": 999});
        let bad = verify_ledger_chain(&entries).unwrap();
        assert!(!bad.valid);
        assert_eq!(bad.broken_at_seq, Some(1));
    }

    fn entries_prev(_: &Value) -> Option<String> {
        None
    }
}
