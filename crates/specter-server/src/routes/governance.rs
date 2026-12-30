use crate::{ApiError, AppState, auth_ctx, rbac::require_writer};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{Value, json};
use specter_core::{
    DeliveryAttestationInput,
    provenance::{DsseEnvelope, sign_delivery_attestation, verify_dsse_envelope},
};
use specter_policy::{builtin_policy_packs, evaluate_policies};
use uuid::Uuid;

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_policies() -> impl IntoResponse {
    Json(json!({ "packs": builtin_policy_packs() }))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn evaluate_raw_policy(Json(input): Json<Value>) -> Result<Json<Value>, ApiError> {
    let verdict = evaluate_policies(&builtin_policy_packs(), &input)
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok(Json(json!(verdict)))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_ledger(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let entries = state
        .db
        .list_audit_ledger(&ctx, 200)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "entries": entries })))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn verify_ledger(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let report = state
        .db
        .verify_audit_ledger(&ctx)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!(report)))
}

#[derive(Debug, Deserialize)]
pub(crate) struct VerifyEnvelopeReq {
    envelope: DsseEnvelope,
    expected_pubkey_hex: Option<String>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn verify_envelope(Json(req): Json<VerifyEnvelopeReq>) -> Json<Value> {
    match verify_dsse_envelope(&req.envelope, req.expected_pubkey_hex.as_deref()) {
        Ok(stmt) => Json(json!({ "valid": true, "statement": stmt })),
        Err(e) => Json(json!({ "valid": false, "error": e.to_string() })),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct RegisterPasskeyReq {
    credential_id: String,
    public_key_hex: String,
    algorithm: Option<String>,
    label: Option<String>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_passkeys(
    headers: HeaderMap,
    State(state): State<AppState>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let creds = state
        .db
        .list_passkeys(&ctx)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "credentials": creds })))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn register_passkey(
    headers: HeaderMap,
    State(state): State<AppState>,
    Json(req): Json<RegisterPasskeyReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let alg = req.algorithm.as_deref().unwrap_or("ed25519");
    if alg != "ed25519" && alg != "es256" {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "algorithm must be 'ed25519' or 'es256'".into(),
        ));
    }
    let cred = state
        .db
        .register_passkey(
            &ctx,
            req.credential_id.trim(),
            req.public_key_hex.trim(),
            alg,
            req.label.as_deref().unwrap_or(""),
        )
        .await
        .map_err(|e| ApiError(StatusCode::BAD_REQUEST, e.to_string()))?;
    Ok((StatusCode::CREATED, Json(json!(cred))))
}

#[derive(Debug, Deserialize)]
pub(crate) struct CommitProvenanceReq {
    artifact_id: Option<Uuid>,
    story_id: String,
    agent_name: String,
    external_session_id: String,
    repo_ref: String,
    commit_sha: String,
    pr_url: Option<String>,
    #[serde(default)]
    files_touched: Vec<String>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_commit_provenance(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let records = state
        .db
        .list_commit_provenance(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "records": records })))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn record_commit_provenance(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<CommitProvenanceReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let (env, sig_hex) = sign_delivery_attestation(
        &state.signer,
        &DeliveryAttestationInput {
            org_id: ctx.org_id,
            project_id,
            artifact_id: req.artifact_id,
            story_id: req.story_id.clone(),
            agent_name: req.agent_name.clone(),
            external_session_id: req.external_session_id.clone(),
            repo_ref: req.repo_ref.clone(),
            commit_sha: req.commit_sha.clone(),
            pr_url: req.pr_url.clone(),
            files_touched: req.files_touched.clone(),
            recorded_by: ctx.actor_id.clone(),
            recorded_at: Utc::now(),
        },
    )
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let rec = state
        .db
        .record_commit_provenance(
            &ctx,
            project_id,
            req.artifact_id,
            &req.story_id,
            &req.agent_name,
            &req.external_session_id,
            &req.repo_ref,
            &req.commit_sha,
            req.pr_url.as_deref(),
            &json!(req.files_touched),
            &serde_json::to_value(&env).unwrap_or(json!({})),
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "record": rec, "signature_hex": sig_hex })),
    ))
}
