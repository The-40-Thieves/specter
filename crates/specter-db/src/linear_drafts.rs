//! Source snapshots are evidence only. Dispatch reads just the reviewed fields.
use crate::{DbError, SpecterDb};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specter_core::{Role, TenantContext};
use sqlx::{Row, postgres::PgRow};
use uuid::Uuid;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LinearIssue {
    pub id: Uuid,
    pub identifier: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub acceptance_criteria: Vec<String>,
    pub url: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LinearDraft {
    pub code: String,
    pub linear_issue: LinearIssue,
    pub scope: String,
    pub acceptance_checks: Vec<String>,
    pub blockers: Vec<String>,
    pub required_reviewer: String,
}

#[derive(Debug, Serialize)]
pub struct DraftReceipt {
    pub id: Uuid,
    pub revision: Uuid,
    pub status: String,
    pub approved_by: Option<String>,
    #[serde(flatten)]
    pub draft: Value,
}

impl From<PgRow> for DraftReceipt {
    fn from(row: PgRow) -> Self {
        Self {
            id: row.get("id"),
            revision: row.get("revision"),
            status: row.get("status"),
            approved_by: row.get("approved_by"),
            draft: row.get("linear_draft"),
        }
    }
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 80
        && key.as_bytes()[0].is_ascii_uppercase()
        && key
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
}

impl SpecterDb {
    #[tracing::instrument(skip_all, fields(%project_id, issue_id = %draft.linear_issue.id))]
    pub async fn import_linear(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
        draft: &LinearDraft,
    ) -> Result<DraftReceipt, DbError> {
        let issue = &draft.linear_issue;
        if ctx.actor_role == Role::Viewer
            || ctx.actor_id.trim().is_empty()
            || !valid_key(&draft.code)
            || !valid_key(&issue.identifier)
            || issue.id.is_nil()
            || issue.title.trim().is_empty()
            || draft.scope.trim().is_empty()
            || draft.required_reviewer.trim().is_empty()
            || draft.required_reviewer == ctx.actor_id
            || draft.acceptance_checks.is_empty()
            || draft
                .acceptance_checks
                .iter()
                .chain(&draft.blockers)
                .any(|s| s.trim().is_empty())
        {
            tracing::warn!("invalid draft or reviewer separation");
            return Err(DbError::Conflict(
                "invalid Linear draft; supply scope, checks and a different reviewer".into(),
            ));
        }
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let payload = json!(draft);
        // The upsert locks the row even on replay. Never rebind codes to a
        // different issue or clear an existing approval for identical content.
        let result = sqlx::query(
            "INSERT INTO work_orders (org_id,project_id,code,title,acceptance_criteria,status,linear_draft,revision,imported_by)
             SELECT $1,id,$3,$4,$5,$6,$7,gen_random_uuid(),$8 FROM projects WHERE id=$2 AND org_id=$1
             ON CONFLICT (org_id,project_id,code) DO UPDATE SET
               title=excluded.title,acceptance_criteria=excluded.acceptance_criteria,status=excluded.status,
               linear_draft=excluded.linear_draft,revision=excluded.revision,imported_by=excluded.imported_by,
               approved_revision=NULL,approved_by=NULL,approved_at=NULL,updated_at=now(),
               branch_name=NULL,commit_sha=NULL,pr_url=NULL
             WHERE work_orders.linear_draft #>> '{linear_issue,id}' = excluded.linear_draft #>> '{linear_issue,id}'
               AND work_orders.linear_draft IS DISTINCT FROM excluded.linear_draft
             RETURNING *")
            .bind(ctx.org_id).bind(project_id).bind(&draft.code).bind(&draft.scope)
            .bind(json!(draft.acceptance_checks)).bind(if draft.blockers.is_empty() { "in_review" } else { "blocked" })
            .bind(&payload).bind(&ctx.actor_id).fetch_optional(&mut *tx).await;
        let receipt = match result {
            Ok(Some(row)) => {
                let receipt = DraftReceipt::from(row);
                Self::append_audit_tx(&mut tx,ctx,Some(project_id),"work_order.linear_imported",
                    &json!({"id":receipt.id,"revision":receipt.revision,"issue_id":issue.id,"required_reviewer":draft.required_reviewer})).await?;
                receipt
            }
            Ok(None) => sqlx::query("SELECT * FROM work_orders WHERE org_id=$1 AND project_id=$2 AND code=$3 AND linear_draft=$4")
                .bind(ctx.org_id).bind(project_id).bind(&draft.code).bind(payload).fetch_optional(&mut *tx).await?
                .ok_or_else(|| DbError::Conflict("project unavailable or work order code already assigned".into()))?.into(),
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => return Err(DbError::Conflict("Linear issue already assigned to another code".into())),
            Err(e) => return Err(e.into()),
        };
        tx.commit().await?;
        tracing::info!(order_id = %receipt.id, revision = %receipt.revision, blocked = !draft.blockers.is_empty(), "draft synchronized");
        Ok(receipt)
    }

    #[tracing::instrument(skip_all, fields(order_id = %id, %revision))]
    pub async fn approve_work_order(
        &self,
        ctx: &TenantContext,
        id: Uuid,
        revision: Uuid,
    ) -> Result<DraftReceipt, DbError> {
        if ctx.actor_role == Role::Viewer {
            return Err(DbError::Conflict("reviewer role required".into()));
        }
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let row = sqlx::query("UPDATE work_orders SET approved_revision=revision, approved_by=$3, approved_at=now(), status='open', updated_at=now()
            WHERE org_id=$1 AND id=$2 AND revision=$4 AND status='in_review' AND approved_revision IS NULL
              AND imported_by<>$3 AND linear_draft->>'required_reviewer'=$3 AND linear_draft->'blockers'='[]'::jsonb RETURNING *")
            .bind(ctx.org_id).bind(id).bind(&ctx.actor_id).bind(revision).fetch_optional(&mut *tx).await?
            .ok_or_else(|| {
                tracing::warn!("reviewer, revision or blocker check denied approval");
                DbError::Conflict("not an unblocked current revision for this reviewer".into())
            })?;
        Self::append_audit_tx(
            &mut tx,
            ctx,
            Some(row.get("project_id")),
            "work_order.approved",
            &json!({"id":id,"revision":revision}),
        )
        .await?;
        tx.commit().await?;
        tracing::info!("work order approval committed");
        Ok(row.into())
    }

    #[tracing::instrument(level = "debug", skip_all, fields(%project_id, %org_id))]
    pub async fn approved_dispatch(
        &self,
        org_id: Uuid,
        project_id: Uuid,
        code: &str,
    ) -> Result<(Uuid, Uuid, Value), DbError> {
        let mut tx = self
            .begin_tenant_tx(&TenantContext {
                org_id,
                actor_id: "dispatch".into(),
                actor_role: Role::Viewer,
            })
            .await?;
        let approval = sqlx::query_as("SELECT id, revision, jsonb_build_object('scope',linear_draft->'scope','acceptance_checks',linear_draft->'acceptance_checks')
            FROM work_orders WHERE org_id=$1 AND project_id=$2 AND code=$3 AND status='open'
              AND approved_revision=revision AND approved_by=linear_draft->>'required_reviewer'
              AND imported_by<>approved_by AND linear_draft->'blockers'='[]'::jsonb")
            .bind(org_id).bind(project_id).bind(code).fetch_optional(&mut *tx).await?
            .ok_or_else(|| DbError::Conflict("an open, unblocked, reviewed work order is required".into()))?;
        tx.commit().await?;
        Ok(approval)
    }

    /// Include review metadata so reviewers can inspect the exact revision before approval.
    #[tracing::instrument(level = "debug", skip_all, fields(%project_id))]
    pub async fn work_order_details(
        &self,
        ctx: &TenantContext,
        project_id: Uuid,
    ) -> Result<Vec<Value>, DbError> {
        let mut tx = self.begin_tenant_tx(ctx).await?;
        let rows = sqlx::query_scalar("SELECT to_jsonb(w) FROM work_orders w WHERE org_id=$1 AND project_id=$2 ORDER BY execution_layer, code")
            .bind(ctx.org_id).bind(project_id).fetch_all(&mut *tx).await?;
        tx.commit().await?;
        Ok(rows)
    }
}
