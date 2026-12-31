//! Role-Based Access Control (RBAC) enforcement helpers for HTTP routes.

use crate::{ApiError, AppState};
use axum::http::StatusCode;
use specter_core::{Role, TenantContext};

/// Ensure `ctx.actor_role` is `Owner` or included in `allowed`.
pub(crate) fn require_role(ctx: &TenantContext, allowed: &[Role]) -> Result<(), ApiError> {
    if ctx.actor_role == Role::Owner || allowed.contains(&ctx.actor_role) {
        return Ok(());
    }
    tracing::warn!(
        org_id = %ctx.org_id,
        actor_id = %ctx.actor_id,
        role = ctx.actor_role.as_str(),
        "rbac denied request"
    );
    Err(ApiError(
        StatusCode::FORBIDDEN,
        format!(
            "role '{}' is not permitted to perform this action",
            ctx.actor_role.as_str()
        ),
    ))
}

/// Allow any non-Viewer role to perform workspace mutations.
pub(crate) fn require_writer(ctx: &TenantContext) -> Result<(), ApiError> {
    require_role(
        ctx,
        &[
            Role::Owner,
            Role::ProductOwner,
            Role::Architect,
            Role::Security,
            Role::Engineer,
            Role::Platform,
        ],
    )
}

/// Require host process execution to be enabled. Roles alone do not grant it.
pub(crate) fn require_exec(state: &AppState) -> Result<(), ApiError> {
    if state.auth.exec_allowed() {
        return Ok(());
    }
    Err(ApiError(
        StatusCode::FORBIDDEN,
        "command execution is disabled (set SPECTER_ALLOW_REMOTE_EXEC=true to enable)".into(),
    ))
}

/// Restrict tenant settings, policies, custom stages, and admin operations.
pub(crate) fn require_admin(ctx: &TenantContext) -> Result<(), ApiError> {
    require_role(
        ctx,
        &[Role::Owner, Role::Security, Role::Platform, Role::Architect],
    )
}
