//! Standardized `agent-decision/v0.1` in-toto v1 attestations and
//! RFC 6962 / Rekor-compatible Merkle transparency bundles.
//!
//! Enables external auditors to verify autonomous agent tool-call decisions,
//! policy outcomes, SpecterVeil actions, and Ed25519 DSSE signatures offline.

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use specter_jcs::canonicalize_serde;
use uuid::Uuid;

use crate::provenance::{
    DsseEnvelope, DsseSignature, Ed25519Signer, INTOTO_PAYLOAD_TYPE, INTOTO_STATEMENT_TYPE,
    InTotoStatement, ProvenanceError, dsse_pae, verify_dsse_envelope,
};

pub const AGENT_DECISION_PREDICATE_TYPE: &str = "https://in-toto.io/attestation/agent-decision/v0.1";
pub const TRANSPARENCY_BUNDLE_VERSION: &str = "0.1";

#[derive(Debug, Clone)]
pub struct AgentDecisionInput {
    pub org_id: Uuid,
    pub agent_id: String,
    pub delegated_principal: String,
    pub actor_role: String,
    pub tool_name: String,
    pub resource: String,
    pub input_sha256: String,
    pub output_sha256: Option<String>,
    pub policy_decision: String, // allow | deny
    pub policy_bundle_sha256: Option<String>,
    pub veil_action: String,
    pub trace_id: String,
    pub decided_at: DateTime<Utc>,
}

/// Sign an `agent-decision/v0.1` in-toto v1 statement wrapped in an Ed25519 DSSE envelope.
pub fn sign_agent_decision_attestation(
    signer: &Ed25519Signer,
    input: &AgentDecisionInput,
) -> Result<(DsseEnvelope, String), ProvenanceError> {
    let mut digest = std::collections::BTreeMap::new();
    digest.insert("sha256".to_string(), input.input_sha256.clone());

    let statement = json!({
        "_type": INTOTO_STATEMENT_TYPE,
        "subject": [{
            "name": format!("specter://orgs/{}/agents/{}/tools/{}", input.org_id, input.agent_id, input.tool_name),
            "digest": digest,
        }],
        "predicateType": AGENT_DECISION_PREDICATE_TYPE,
        "predicate": {
            "orgId": input.org_id.to_string(),
            "agentId": input.agent_id,
            "delegatedPrincipal": input.delegated_principal,
            "actorRole": input.actor_role,
            "toolName": input.tool_name,
            "resource": input.resource,
            "inputSha256": input.input_sha256,
            "outputSha256": input.output_sha256,
            "policyDecision": input.policy_decision,
            "policyBundleSha256": input.policy_bundle_sha256,
            "veilAction": input.veil_action,
            "traceId": input.trace_id,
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

/// RFC 6962 / Rekor-compatible Merkle transparency bundle wrapping a DSSE envelope.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransparencyBundle {
    pub bundle_version: String,
    pub log_origin: String,
    pub integrated_time: String,
    pub leaf_sha256: String,
    pub inclusion_root: String,
    pub inclusion_hashes: Vec<String>,
    pub envelope: DsseEnvelope,
}

fn merkle_leaf_hash(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update([0x00u8]);
    h.update(data);
    h.finalize().into()
}

fn merkle_node_hash(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update([0x01u8]);
    h.update(left);
    h.update(right);
    h.finalize().into()
}

/// Build a self-verifiable transparency bundle anchored to a deterministic Merkle root.
/// When `siblings` is empty, the inclusion root equals the RFC 6962 leaf hash (singleton tree).
pub fn build_transparency_bundle(
    envelope: &DsseEnvelope,
    log_origin: &str,
    siblings: &[[u8; 32]],
) -> Result<TransparencyBundle, ProvenanceError> {
    let env_val = serde_json::to_value(envelope)?;
    let canonical = canonicalize_serde(&env_val)?;
    let leaf = merkle_leaf_hash(canonical.as_bytes());
    let mut cur = leaf;
    let mut inclusion_hashes = Vec::with_capacity(siblings.len());
    for sib in siblings {
        cur = merkle_node_hash(&cur, sib);
        inclusion_hashes.push(hex::encode(sib));
    }
    Ok(TransparencyBundle {
        bundle_version: TRANSPARENCY_BUNDLE_VERSION.to_string(),
        log_origin: log_origin.to_string(),
        integrated_time: Utc::now().to_rfc3339(),
        leaf_sha256: hex::encode(leaf),
        inclusion_root: hex::encode(cur),
        inclusion_hashes,
        envelope: envelope.clone(),
    })
}

/// Verify both the Ed25519 DSSE signature AND the RFC 6962 Merkle leaf/inclusion proof.
pub fn verify_transparency_bundle(
    bundle: &TransparencyBundle,
    expected_pubkey_hex: Option<&str>,
) -> Result<InTotoStatement, ProvenanceError> {
    let env_val = serde_json::to_value(&bundle.envelope)?;
    let canonical = canonicalize_serde(&env_val)?;
    let leaf = merkle_leaf_hash(canonical.as_bytes());
    let leaf_hex = hex::encode(leaf);
    if leaf_hex != bundle.leaf_sha256 {
        return Err(ProvenanceError::SignatureInvalid(
            "transparency bundle leaf_sha256 mismatch".into(),
        ));
    }
    let mut cur = leaf;
    for sib_hex in &bundle.inclusion_hashes {
        let sib_bytes = hex::decode(sib_hex)?;
        let sib: [u8; 32] = sib_bytes.try_into().map_err(|_| {
            ProvenanceError::SignatureInvalid("invalid Merkle sibling hash length".into())
        })?;
        cur = merkle_node_hash(&cur, &sib);
    }
    if hex::encode(cur) != bundle.inclusion_root {
        return Err(ProvenanceError::SignatureInvalid(
            "transparency bundle inclusion_root mismatch".into(),
        ));
    }
    verify_dsse_envelope(&bundle.envelope, expected_pubkey_hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_input() -> AgentDecisionInput {
        AgentDecisionInput {
            org_id: Uuid::nil(),
            agent_id: "specter-vmcp".into(),
            delegated_principal: "alice@example.com".into(),
            actor_role: "owner".into(),
            tool_name: "veil_scan".into(),
            resource: "vmcp://specter-self/veil_scan".into(),
            input_sha256: "a".repeat(64),
            output_sha256: Some("b".repeat(64)),
            policy_decision: "allow".into(),
            policy_bundle_sha256: Some("c".repeat(64)),
            veil_action: "tokenize".into(),
            trace_id: "trace-001".into(),
            decided_at: Utc::now(),
        }
    }

    #[test]
    fn signs_and_verifies_agent_decision_transparency_bundle() {
        let signer = Ed25519Signer::from_seed_bytes("test-agent-key", [5u8; 32]);
        let (env, sig_hex) = sign_agent_decision_attestation(&signer, &sample_input()).unwrap();
        assert_eq!(sig_hex.len(), 128);

        let bundle = build_transparency_bundle(&env, "specter.local/log/v1", &[]).unwrap();
        let stmt = verify_transparency_bundle(&bundle, Some(&signer.public_key_hex())).unwrap();
        assert_eq!(stmt.predicate_type, AGENT_DECISION_PREDICATE_TYPE);
        assert_eq!(stmt.predicate["policyDecision"], "allow");

        // With Merkle sibling
        let sib = [9u8; 32];
        let bundle2 = build_transparency_bundle(&env, "rekor-compat.local", &[sib]).unwrap();
        assert!(verify_transparency_bundle(&bundle2, Some(&signer.public_key_hex())).is_ok());

        // Tampered leaf_sha256 MUST fail
        let mut tampered = bundle.clone();
        tampered.leaf_sha256 = "0".repeat(64);
        assert!(verify_transparency_bundle(&tampered, None).is_err());

        // Tampered inclusion_root MUST fail
        let mut tampered_root = bundle2.clone();
        tampered_root.inclusion_root = "f".repeat(64);
        assert!(verify_transparency_bundle(&tampered_root, None).is_err());
    }
}
