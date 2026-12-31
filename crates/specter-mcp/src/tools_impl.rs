//! Helper implementations for `SpecterMcpServer` tool handlers.

use crate::SpecterMcpServer;
use crate::params::{
    ApproveGateParams, GenerateStageParams, OpenGatePaneParams, OpenScorePaneParams,
    OpenSkillsPaneParams, ReadSkillParams, RecordCommitProvenanceParams, ScanRepoParams,
    SyncGitHubParams, SyncLinearParams, gate_inline_meta, score_inline_meta, skills_inline_meta,
};
use rmcp::{
    ErrorData as McpError,
    model::{CallToolResult, ContentBlock},
};
use serde_json::json;
use specter_analyzer::{SpecterScoreReport, scan_repository};
use specter_connectors::{sync_github_or_dry_run, sync_linear_or_dry_run};
use specter_core::{
    Artifact, DeliveryAttestationInput, GateAttestationInput, Stage, approved_upstream_context,
    check_role_permission, check_stage_prerequisites,
    provenance::{sign_delivery_attestation, sign_gate_attestation},
};
use specter_policy::{PolicyVerdict, evaluate_stage_gate};
use std::collections::HashSet;
use std::path::Path;
use uuid::Uuid;

/// Both score tools enforce the workspace boundary before calling the CLI analyzer.
#[tracing::instrument(level = "debug", skip_all)]
fn scan_workspace(target: &str) -> Result<SpecterScoreReport, McpError> {
    let path = specter_core::validate_workspace_dir(Path::new(target))
        .map_err(|e| McpError::invalid_params(e, None))?;
    let report =
        scan_repository(&path).map_err(|e| McpError::internal_error(e.to_string(), None))?;
    tracing::debug!(
        score = report.overall_score,
        files = report.metrics.files_scanned,
        evidence = report.metrics.maintenance_evidence.is_some(),
        "MCP repository scan complete"
    );
    Ok(report)
}

fn score_payload(report: &SpecterScoreReport) -> Result<serde_json::Value, McpError> {
    report.to_json_value().map_err(|e| {
        tracing::error!(error = %e, "Failed to encode MCP score report");
        McpError::internal_error("Failed to encode score report", None)
    })
}

impl SpecterMcpServer {
    /// Evaluate the stored artifact against the built-in packs and the tenant's own policies.
    async fn evaluate_gate(&self, artifact: &Artifact) -> Result<PolicyVerdict, String> {
        let ctx = &self.state.default_ctx;
        let stage = Stage::parse(&artifact.stage).ok_or("invalid artifact stage")?;
        let policies = self
            .require_db()?
            .list_custom_policies(ctx)
            .await
            .map_err(|e| e.to_string())?;
        evaluate_stage_gate(ctx.org_id, stage, &artifact.content_json, &policies)
            .map_err(|e| e.to_string())
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_open_gate_pane(
        &self,
        p: OpenGatePaneParams,
    ) -> Result<CallToolResult, McpError> {
        // Nothing has been evaluated yet, which must not be shown as a pass.
        let not_evaluated =
            |reason: &str| json!({ "passed": false, "violations": [reason], "warnings": [] });
        let mut sc = json!({
            "stage": "pipeline",
            "title": "Specter Pipeline Gate",
            "policy": not_evaluated("No artifact was evaluated.")
        });
        if let (Some(db), Some(aid_str)) = (&self.state.db, &p.artifact_id)
            && let Ok(aid) = Uuid::parse_str(aid_str)
            && let Ok(art) = db.get_artifact(&self.state.default_ctx, aid).await
        {
            let verdict = match self.evaluate_gate(&art).await {
                Ok(verdict) => json!(verdict),
                Err(error) => {
                    tracing::error!(%error, "Gate pane evaluation failed");
                    not_evaluated("Policy evaluation failed.")
                }
            };
            sc = json!({
                "stage": art.stage,
                "title": art.title,
                "artifact_id": art.id,
                "content_sha256": art.content_sha256,
                "status": art.status,
                "policy": verdict,
                "options": art.content_json.get("options").cloned().unwrap_or(json!([])),
            });
        }
        let mut res =
            CallToolResult::success(vec![ContentBlock::text("Opened Specter Pipeline Gate.")]);
        res.structured_content = Some(sc);
        res.meta = Some(gate_inline_meta());
        Ok(res)
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_open_score_pane(
        &self,
        p: OpenScorePaneParams,
    ) -> Result<CallToolResult, McpError> {
        let target = p.path.unwrap_or_else(|| ".".to_string());
        let (text, sc) = match scan_workspace(&target) {
            Ok(report) => (
                format!(
                    "SpecterScore™ {} (NIST {})",
                    report.score_label(),
                    report.nist_grade
                ),
                score_payload(&report)?,
            ),
            Err(e) => (
                format!("SpecterScore™ ready (scan error for '{target}': {e})"),
                json!({ "repo_path": target, "overall_score": 0, "nist_grade": "-", "dimensions": {}, "findings": [] }),
            ),
        };
        let mut res = CallToolResult::success(vec![ContentBlock::text(text)]);
        res.structured_content = Some(sc);
        res.meta = Some(score_inline_meta());
        Ok(res)
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_open_skills_pane(
        &self,
        p: OpenSkillsPaneParams,
    ) -> Result<CallToolResult, McpError> {
        let mut sc = self.skills.skills_payload_json();
        if let Some(uri) = p.uri.as_deref()
            && let Some(read_res) = self.skills.read_resource(uri)
            && let Some(rmcp::model::ResourceContents::TextResourceContents { text, .. }) =
                read_res.contents.first()
            && let Some(obj) = sc.as_object_mut()
        {
            obj.insert("selected_uri".into(), json!(uri));
            obj.insert("selected_content".into(), json!(text));
        }
        let count = sc
            .get("skills")
            .and_then(|v| v.as_array())
            .map_or(0, Vec::len);
        let mut res = CallToolResult::success(vec![ContentBlock::text(format!(
            "Opened Specter Skills Explorer ({count} SEP-2640 skills, source={}).",
            self.skills.source_label()
        ))]);
        res.structured_content = Some(sc);
        res.meta = Some(skills_inline_meta());
        Ok(res)
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_read_skill(
        &self,
        p: ReadSkillParams,
    ) -> Result<CallToolResult, McpError> {
        let read_res = self.skills.read_resource(&p.uri).ok_or_else(|| {
            McpError::resource_not_found(format!("unknown skill resource {}", p.uri), None)
        })?;
        let Some(rmcp::model::ResourceContents::TextResourceContents { text, .. }) =
            read_res.contents.first()
        else {
            return Err(McpError::internal_error(
                "skill resource is not UTF-8 text",
                None,
            ));
        };
        let manifest = self.skills.file_manifest_entry(&p.uri);
        let (digest, size, verified) = match &manifest {
            Some(entry) => (
                Some(entry.digest.clone()),
                Some(entry.size),
                entry.verify(text.as_bytes()).is_ok(),
            ),
            None => (None, Some(text.len() as u64), false),
        };
        let mut res = CallToolResult::success(vec![ContentBlock::text(text.clone())]);
        res.structured_content = Some(json!({
            "uri": p.uri,
            "content": text,
            "digest": digest,
            "size": size,
            "verified": verified,
        }));
        Ok(res)
    }

    /// Return the scan even when optional project history cannot be updated.
    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_scan_repo(
        &self,
        p: ScanRepoParams,
    ) -> Result<CallToolResult, McpError> {
        let report = scan_workspace(&p.path)?;
        let payload = score_payload(&report)?;
        if let (Some(db), Some(pid_str)) = (&self.state.db, &p.project_id)
            && let Ok(project_id) = Uuid::parse_str(pid_str)
            && let Err(e) = db
                .record_repo_scan(
                    &self.state.default_ctx,
                    project_id,
                    &report.repo_path,
                    None,
                    report.overall_score,
                    &report.nist_grade,
                    &payload["dimensions"],
                    &payload["findings"],
                    &payload["metrics"],
                )
                .await
        {
            tracing::warn!(%project_id, error = %e, "failed to persist repo scan from MCP");
        }
        let text = format!(
            "SpecterScore™ for {}: {} (NIST Grade {}) — {} files scanned, {} findings",
            report.repo_path,
            report.score_label(),
            report.nist_grade,
            report.metrics.files_scanned,
            report.findings.len()
        );
        let mut res = CallToolResult::success(vec![ContentBlock::text(text)]);
        res.structured_content = Some(payload);
        res.meta = Some(score_inline_meta());
        Ok(res)
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_generate_stage(&self, p: GenerateStageParams) -> String {
        let db = match self.require_db() {
            Ok(d) => d,
            Err(e) => return json!({ "ok": false, "error": e }).to_string(),
        };
        let Ok(project_id) = Uuid::parse_str(&p.project_id) else {
            return json!({ "ok": false, "error": "invalid project_id" }).to_string();
        };
        let Some(stage) = Stage::parse(&p.stage) else {
            return json!({ "ok": false, "error": format!("unknown stage '{}'", p.stage) })
                .to_string();
        };
        let project = match db.get_project(&self.state.default_ctx, project_id).await {
            Ok(pr) => pr,
            Err(e) => return json!({ "ok": false, "error": e.to_string() }).to_string(),
        };
        let existing = match db.list_artifacts(&self.state.default_ctx, project_id).await {
            Ok(artifacts) => artifacts,
            Err(e) => return json!({ "ok": false, "error": e.to_string() }).to_string(),
        };
        let upstream_context = approved_upstream_context(stage, &existing);
        let generated = match self
            .state
            .llm
            .generate_stage(&project.name, stage, &p.prompt, &upstream_context)
            .await
        {
            Ok(g) => g,
            Err(e) => return json!({ "ok": false, "error": e.to_string() }).to_string(),
        };
        let upstream = p
            .upstream_artifact_id
            .as_deref()
            .and_then(|s| Uuid::parse_str(s).ok());
        match db
            .create_artifact(
                &self.state.default_ctx,
                project_id,
                stage.as_str(),
                &generated.title,
                &generated.content_json,
                &generated.content_md,
                None,
                upstream,
            )
            .await
        {
            Ok(art) => {
                if let Err(e) = db
                    .record_llm_invocation(
                        &self.state.default_ctx,
                        Some(project_id),
                        Some(art.id),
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
                    tracing::warn!(%project_id, artifact_id = %art.id, error = %e, "failed to record llm invocation from MCP");
                }
                serde_json::to_string_pretty(&art).unwrap_or_default()
            }
            Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
        }
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_approve_gate(
        &self,
        p: ApproveGateParams,
    ) -> Result<CallToolResult, McpError> {
        let db = self
            .require_db()
            .map_err(|e| McpError::internal_error(e, None))?;
        let artifact_id = Uuid::parse_str(&p.artifact_id)
            .map_err(|e| McpError::invalid_params(e.to_string(), None))?;
        let mut artifact = db
            .get_artifact(&self.state.default_ctx, artifact_id)
            .await
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;
        let stage = Stage::parse(&artifact.stage)
            .ok_or_else(|| McpError::internal_error("invalid artifact stage", None))?;
        check_role_permission(self.state.default_ctx.actor_role, stage)
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;
        if let Some(opt) = &p.selected_option_id {
            artifact = db
                .select_artifact_option(&self.state.default_ctx, artifact_id, opt)
                .await
                .map_err(|e| McpError::internal_error(e.to_string(), None))?;
        }
        let decision = p.decision.as_deref().unwrap_or("approved");
        let verdict = self
            .evaluate_gate(&artifact)
            .await
            .map_err(|e| McpError::internal_error(e, None))?;
        let eval_row = db
            .record_policy_evaluation(
                &self.state.default_ctx,
                artifact.project_id,
                Some(artifact.id),
                &verdict.pack_bundle_sha256,
                &verdict.input_sha256,
                verdict.passed,
                &json!(verdict.violations),
                &json!(verdict.warnings),
            )
            .await
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;
        if decision == "approved" {
            let existing = db
                .list_artifacts(&self.state.default_ctx, artifact.project_id)
                .await
                .map_err(|e| McpError::internal_error(e.to_string(), None))?;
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
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;
        }
        let (envelope, sig_hex) = sign_gate_attestation(
            &self.state.signer,
            &GateAttestationInput {
                org_id: self.state.default_ctx.org_id,
                project_id: artifact.project_id,
                artifact_id: artifact.id,
                stage: artifact.stage.clone(),
                decision: decision.to_string(),
                content_sha256: artifact.content_sha256.clone(),
                actor_id: self.state.default_ctx.actor_id.clone(),
                actor_role: self.state.default_ctx.actor_role.as_str().to_string(),
                policy_bundle_sha256: Some(verdict.pack_bundle_sha256.clone()),
                upstream_digests: vec![],
                llm_invocation_digests: vec![],
                rationale: p.rationale.clone().unwrap_or_default(),
                hitl_method: Some("mcp_gate".into()),
                decided_at: chrono::Utc::now(),
            },
        )
        .map_err(|e| McpError::internal_error(e.to_string(), None))?;
        let approval = db
            .record_gate_approval(
                &self.state.default_ctx,
                artifact.project_id,
                artifact.id,
                &artifact.stage,
                decision,
                Some(eval_row.id),
                &artifact.content_sha256,
                &serde_json::to_value(&envelope).unwrap_or(json!({})),
                self.state.signer.key_id(),
                &sig_hex,
                p.rationale.as_deref().unwrap_or(""),
            )
            .await
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;
        let mut res = CallToolResult::success(vec![ContentBlock::text(format!(
            "Gate {} for '{}' ({}) — key={} sig={}…",
            approval.decision.to_uppercase(),
            artifact.title,
            artifact.stage,
            approval.ed25519_key_id,
            approval.signature_hex.chars().take(16).collect::<String>()
        ))]);
        res.structured_content = Some(json!({
            "stage": artifact.stage,
            "title": artifact.title,
            "artifact_id": artifact.id,
            "content_sha256": artifact.content_sha256,
            "decision": approval.decision,
            "policy": verdict,
            "signature_hex": approval.signature_hex,
            "ed25519_key_id": approval.ed25519_key_id,
            "options": artifact.content_json.get("options").cloned().unwrap_or(json!([])),
        }));
        res.meta = Some(gate_inline_meta());
        Ok(res)
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_record_commit_provenance(
        &self,
        p: RecordCommitProvenanceParams,
    ) -> String {
        let db = match self.require_db() {
            Ok(d) => d,
            Err(e) => return json!({ "ok": false, "error": e }).to_string(),
        };
        let Ok(project_id) = Uuid::parse_str(&p.project_id) else {
            return json!({ "ok": false, "error": "invalid project_id" }).to_string();
        };
        let artifact_id = p
            .artifact_id
            .as_deref()
            .and_then(|s| Uuid::parse_str(s).ok());
        let (env, _) = match sign_delivery_attestation(
            &self.state.signer,
            &DeliveryAttestationInput {
                org_id: self.state.default_ctx.org_id,
                project_id,
                artifact_id,
                story_id: p.story_id.clone(),
                agent_name: p.agent_name.clone(),
                external_session_id: p.external_session_id.clone(),
                repo_ref: p.repo_ref.clone(),
                commit_sha: p.commit_sha.clone(),
                pr_url: p.pr_url.clone(),
                files_touched: p.files_touched.clone(),
                recorded_by: self.state.default_ctx.actor_id.clone(),
                recorded_at: chrono::Utc::now(),
            },
        ) {
            Ok(pair) => pair,
            Err(e) => return json!({ "ok": false, "error": e.to_string() }).to_string(),
        };
        crate::format_tool_result(
            db.record_commit_provenance(
                &self.state.default_ctx,
                project_id,
                artifact_id,
                &p.story_id,
                &p.agent_name,
                &p.external_session_id,
                &p.repo_ref,
                &p.commit_sha,
                p.pr_url.as_deref(),
                &json!(p.files_touched),
                &serde_json::to_value(&env).unwrap_or(json!({})),
            )
            .await,
        )
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_sync_github(&self, p: SyncGitHubParams) -> String {
        let db = match self.require_db() {
            Ok(d) => d,
            Err(e) => return json!({ "ok": false, "error": e }).to_string(),
        };
        let Ok(project_id) = Uuid::parse_str(&p.project_id) else {
            return json!({ "ok": false, "error": "invalid project_id" }).to_string();
        };
        let out = match sync_github_or_dry_run(&p.owner, &p.repo).await {
            Ok(o) => o,
            Err(e) => return json!({ "ok": false, "error": e.to_string() }).to_string(),
        };
        crate::format_tool_result(
            db.record_external_link(
                &self.state.default_ctx,
                project_id,
                None,
                &out.provider,
                &out.external_id,
                &out.external_url,
                &out.status,
            )
            .await,
        )
    }

    #[tracing::instrument(level = "debug", skip_all)]
    pub(crate) async fn handle_sync_linear(&self, p: SyncLinearParams) -> String {
        let db = match self.require_db() {
            Ok(d) => d,
            Err(e) => return json!({ "ok": false, "error": e }).to_string(),
        };
        let Ok(project_id) = Uuid::parse_str(&p.project_id) else {
            return json!({ "ok": false, "error": "invalid project_id" }).to_string();
        };
        let artifact_id = p
            .artifact_id
            .as_deref()
            .and_then(|s| Uuid::parse_str(s).ok());
        let out = match sync_linear_or_dry_run(
            &p.team_id,
            &p.title,
            p.description.as_deref().unwrap_or(""),
        )
        .await
        {
            Ok(o) => o,
            Err(e) => return json!({ "ok": false, "error": e.to_string() }).to_string(),
        };
        crate::format_tool_result(
            db.record_external_link(
                &self.state.default_ctx,
                project_id,
                artifact_id,
                &out.provider,
                &out.external_id,
                &out.external_url,
                &out.status,
            )
            .await,
        )
    }
}
