use crate::{
    ApiError, AppState, auth_ctx,
    passkey::{PasskeyAssertionPayload, generate_challenge_b64, verify_ed25519_assertion},
    rbac::require_writer,
};
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use chrono::{Duration, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use specter_core::{
    Artifact, GateAttestationInput, Stage, TenantContext, approved_upstream_context,
    check_role_permission, check_stage_prerequisites, compile_app_context,
    provenance::sign_gate_attestation,
};
use specter_policy::{PolicyVerdict, evaluate_stage_gate};
use std::collections::HashSet;
use uuid::Uuid;

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_artifacts(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let artifacts = state
        .db
        .list_artifacts(&ctx, id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "artifacts": artifacts })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct GenerateStageReq {
    stage: String,
    prompt: String,
    upstream_artifact_id: Option<Uuid>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn generate_stage(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
    Json(req): Json<GenerateStageReq>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let stage = Stage::parse(&req.stage)
        .ok_or_else(|| ApiError(StatusCode::BAD_REQUEST, "invalid stage".into()))?;
    let project = state
        .db
        .get_project(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    let existing = state
        .db
        .list_artifacts(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let upstream = approved_upstream_context(stage, &existing);
    let generated = state
        .llm
        .generate_stage(&project.name, stage, &req.prompt, &upstream)
        .await
        .map_err(|e| ApiError(StatusCode::BAD_GATEWAY, e.to_string()))?;
    let artifact = state
        .db
        .create_artifact(
            &ctx,
            project_id,
            stage.as_str(),
            &generated.title,
            &generated.content_json,
            &generated.content_md,
            None,
            req.upstream_artifact_id,
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    if let Err(e) = state
        .db
        .record_llm_invocation(
            &ctx,
            Some(project_id),
            Some(artifact.id),
            &generated.provider,
            &generated.model,
            &generated.prompt_sha256,
            &generated.output_sha256,
            generated.input_tokens,
            generated.output_tokens,
            generated.latency_ms,
        )
        .await
    {
        tracing::warn!(%project_id, artifact_id = %artifact.id, error = %e, "failed to record llm invocation");
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "artifact": artifact,
            "llm": {
                "provider": generated.provider,
                "model": generated.model,
                "prompt_sha256": generated.prompt_sha256,
                "output_sha256": generated.output_sha256,
            }
        })),
    ))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_rtm(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let links = state
        .db
        .list_artifact_links(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "links": links })))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn get_app_context(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let project = state
        .db
        .get_project(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    let artifacts = state
        .db
        .list_artifacts(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let snap = compile_app_context(&project, &artifacts)
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!(snap)))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn list_approvals(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(project_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let approvals = state
        .db
        .list_gate_approvals(&ctx, project_id)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "approvals": approvals })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct SelectOptionReq {
    option_id: String,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn select_option(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(artifact_id): Path<Uuid>,
    Json(req): Json<SelectOptionReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let updated = state
        .db
        .select_artifact_option(&ctx, artifact_id, req.option_id.trim())
        .await
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    Ok(Json(json!(updated)))
}

/// Evaluate the stored artifact against the built-in packs and the tenant's own policies.
async fn evaluate_gate(
    state: &AppState,
    ctx: &TenantContext,
    artifact: &Artifact,
) -> Result<PolicyVerdict, ApiError> {
    let stage = Stage::parse(&artifact.stage)
        .ok_or_else(|| ApiError(StatusCode::BAD_REQUEST, "invalid artifact stage".into()))?;
    let policies = state
        .db
        .list_custom_policies(ctx)
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    evaluate_stage_gate(ctx.org_id, stage, &artifact.content_json, &policies)
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn evaluate_artifact_policy(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(artifact_id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let artifact = state
        .db
        .get_artifact(&ctx, artifact_id)
        .await
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    let verdict = evaluate_gate(&state, &ctx, &artifact).await?;
    let row = state
        .db
        .record_policy_evaluation(
            &ctx,
            artifact.project_id,
            Some(artifact.id),
            &verdict.pack_bundle_sha256,
            &verdict.input_sha256,
            verdict.passed,
            &json!(verdict.violations),
            &json!(verdict.warnings),
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "evaluation": row, "verdict": verdict })))
}

/// Issue a single-use WebAuthn HITL challenge bound to `(artifact_id, content_sha256)`.
#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn create_gate_challenge(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(artifact_id): Path<Uuid>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    require_writer(&ctx)?;
    let artifact = state
        .db
        .get_artifact(&ctx, artifact_id)
        .await
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    let challenge_b64 = generate_challenge_b64()
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let expires_at = Utc::now() + Duration::minutes(5);
    let ch = state
        .db
        .create_hitl_challenge(
            &ctx,
            artifact.id,
            &artifact.content_sha256,
            &challenge_b64,
            expires_at,
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok((StatusCode::CREATED, Json(json!(ch))))
}

#[derive(Debug, Deserialize)]
pub(crate) struct GateDecisionReq {
    decision: Option<String>,
    selected_option_id: Option<String>,
    rationale: Option<String>,
    passkey_assertion: Option<PasskeyAssertionPayload>,
}

#[tracing::instrument(level = "trace", skip_all)]
pub(crate) async fn decide_gate(
    headers: HeaderMap,
    State(state): State<AppState>,
    Path(artifact_id): Path<Uuid>,
    Json(req): Json<GateDecisionReq>,
) -> Result<Json<Value>, ApiError> {
    let ctx = auth_ctx(&headers, &state).await?;
    let mut artifact = state
        .db
        .get_artifact(&ctx, artifact_id)
        .await
        .map_err(|e| ApiError(StatusCode::NOT_FOUND, e.to_string()))?;
    let stage = Stage::parse(&artifact.stage)
        .ok_or_else(|| ApiError(StatusCode::BAD_REQUEST, "invalid artifact stage".into()))?;
    check_role_permission(ctx.actor_role, stage)
        .map_err(|e| ApiError(StatusCode::FORBIDDEN, e.to_string()))?;

    let mut hitl_method = "session".to_string();
    if let Some(ref assertion) = req.passkey_assertion {
        let ch_id = Uuid::parse_str(&assertion.challenge_id).map_err(|e| {
            ApiError(
                StatusCode::BAD_REQUEST,
                format!("invalid challenge_id: {e}"),
            )
        })?;
        let ch = state
            .db
            .consume_hitl_challenge(&ctx, ch_id)
            .await
            .map_err(|e| ApiError(StatusCode::CONFLICT, e.to_string()))?;
        if ch.artifact_id != artifact.id || ch.content_sha256 != artifact.content_sha256 {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "HITL challenge does not match artifact digest".into(),
            ));
        }
        let cred = state
            .db
            .get_passkey_by_credential_id(&ctx, &assertion.credential_id)
            .await
            .map_err(|e| ApiError(StatusCode::UNAUTHORIZED, e.to_string()))?;
        let new_count = verify_ed25519_assertion(
            &ch.challenge_b64,
            &cred.public_key_hex,
            cred.sign_count,
            assertion,
        )
        .map_err(|e| ApiError(StatusCode::UNAUTHORIZED, e.to_string()))?;
        let _ = state
            .db
            .bump_passkey_sign_count(&ctx, &cred.credential_id, new_count)
            .await;
        hitl_method = "webauthn_passkey".to_string();
    }

    if let Some(ref opt) = req.selected_option_id {
        artifact = state
            .db
            .select_artifact_option(&ctx, artifact_id, opt.trim())
            .await
            .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }

    let decision = req.decision.as_deref().unwrap_or("approved");
    if decision != "approved" && decision != "rejected" {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "decision must be 'approved' or 'rejected'".into(),
        ));
    }

    let verdict = evaluate_gate(&state, &ctx, &artifact).await?;
    let eval_row = state
        .db
        .record_policy_evaluation(
            &ctx,
            artifact.project_id,
            Some(artifact.id),
            &verdict.pack_bundle_sha256,
            &verdict.input_sha256,
            verdict.passed,
            &json!(verdict.violations),
            &json!(verdict.warnings),
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if decision == "approved" {
        let existing = state
            .db
            .list_artifacts(&ctx, artifact.project_id)
            .await
            .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let approved_stages: HashSet<Stage> = existing
            .iter()
            .filter(|a| a.status == "approved")
            .filter_map(|a| Stage::parse(&a.stage))
            .collect();
        check_stage_prerequisites(
            stage,
            &approved_stages,
            artifact.selected_option_id.as_deref(),
            Some(verdict.passed),
        )
        .and_then(|()| verdict.ensure_not_blocked(stage))
        .map_err(|e| ApiError(StatusCode::UNPROCESSABLE_ENTITY, e.to_string()))?;
    }

    let (envelope, sig_hex) = sign_gate_attestation(
        &state.signer,
        &GateAttestationInput {
            org_id: ctx.org_id,
            project_id: artifact.project_id,
            artifact_id: artifact.id,
            stage: artifact.stage.clone(),
            decision: decision.to_string(),
            content_sha256: artifact.content_sha256.clone(),
            actor_id: ctx.actor_id.clone(),
            actor_role: ctx.actor_role.as_str().to_string(),
            policy_bundle_sha256: Some(verdict.pack_bundle_sha256.clone()),
            upstream_digests: vec![],
            llm_invocation_digests: vec![],
            rationale: req.rationale.clone().unwrap_or_default(),
            hitl_method: Some(hitl_method.clone()),
            decided_at: Utc::now(),
        },
    )
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let approval = state
        .db
        .record_gate_approval(
            &ctx,
            artifact.project_id,
            artifact.id,
            &artifact.stage,
            decision,
            Some(eval_row.id),
            &artifact.content_sha256,
            &serde_json::to_value(&envelope).unwrap_or(json!({})),
            state.signer.key_id(),
            &sig_hex,
            req.rationale.as_deref().unwrap_or(""),
        )
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(
        json!({ "approval": approval, "verdict": verdict, "hitl_method": hitl_method }),
    ))
}
