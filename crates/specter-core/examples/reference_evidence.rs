//! Local, ephemeral reference evidence. Not a delivery or approval attestation.
use serde_json::{Value, json};
use specter_core::{
    Ed25519Signer,
    provenance::{INTOTO_STATEMENT_TYPE, sign_intoto_statement},
    verify_dsse_envelope,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let report: Value = serde_json::from_reader(std::io::stdin().lock())?;
    let subject = report["source_sha256"]
        .as_object()
        .ok_or("missing source hashes")?
        .iter()
        .map(|(name, digest)| json!({"name":name,"digest":{"sha256":digest}}))
        .collect::<Vec<_>>();
    if report["delivered"] != false
        || report["issue"] != "THE-2287"
        || subject.len() != 2
        || report["failed_before"]
            .as_array()
            .is_none_or(|a| a.len() != 7)
        || report["failed_before"] != report["passed_after"]
    {
        return Err("expected local THE-2287 replay, not delivery evidence".into());
    }
    let signer = Ed25519Signer::generate("ephemeral-local-reference")?;
    let (envelope, _) = sign_intoto_statement(
        &signer,
        &json!({
            "_type": INTOTO_STATEMENT_TYPE, "subject":subject,
            "predicateType":"urn:specter:local-replay:v1", "predicate": report
        }),
    )?;
    verify_dsse_envelope(&envelope, Some(&signer.public_key_hex()))?;
    serde_json::to_writer_pretty(std::io::stdout().lock(), &envelope)?;
    Ok(())
}
