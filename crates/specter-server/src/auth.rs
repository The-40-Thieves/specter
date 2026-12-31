//! Decoupled `AuthAdapter` supporting:
//! 1. Local Personal Solo Mode, opt-in only (`SPECTER_PERSONAL_MODE=true`)
//! 2. Supabase Auth / custom HS256 JWT (`SPECTER_JWT_SECRET`)
//! 3. Enterprise OIDC / JWKS RS256/ES256 verification (`SPECTER_OIDC_JWKS_URL`)
//!
//! Never trusts an unverified `org_id` from request bodies or query strings.

use axum::http::HeaderMap;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header, jwk::JwkSet};
use serde::Deserialize;
use specter_core::{Role, TenantContext, domain::PERSONAL_ORG_ID};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct AuthConfig {
    pub personal_mode: bool,
    pub personal_org_id: Uuid,
    /// Allow authenticated callers to start processes on this host outside personal mode.
    pub remote_exec: bool,
    pub jwt_secret: Option<String>,
    pub oidc_jwks_url: Option<String>,
    pub oidc_issuer: Option<String>,
    pub oidc_audience: Option<String>,
    jwks_cache: Arc<RwLock<Option<(Instant, JwkSet)>>>,
}

/// Only an explicit affirmative value enables a security-relevant switch.
fn flag_enabled(raw: Option<&str>) -> bool {
    raw.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

impl AuthConfig {
    /// Single-user local configuration: every request acts as the owner of `org_id`.
    #[must_use]
    pub fn personal(org_id: Uuid) -> Self {
        Self {
            personal_mode: true,
            personal_org_id: org_id,
            remote_exec: false,
            jwt_secret: None,
            oidc_jwks_url: None,
            oidc_issuer: None,
            oidc_audience: None,
            jwks_cache: Arc::new(RwLock::new(None)),
        }
    }

    /// Require HS256 bearer tokens signed with `secret`.
    #[must_use]
    pub fn hs256(secret: &str) -> Self {
        Self {
            personal_mode: false,
            jwt_secret: Some(secret.to_string()),
            ..Self::personal(PERSONAL_ORG_ID)
        }
    }

    /// Whether at least one authentication method can succeed.
    #[must_use]
    pub fn is_configured(&self) -> bool {
        self.personal_mode || self.jwt_secret.is_some() || self.oidc_jwks_url.is_some()
    }

    /// Whether callers may start coding agents, recipes or stdio MCP servers here.
    #[must_use]
    pub fn exec_allowed(&self) -> bool {
        self.personal_mode || self.remote_exec
    }

    #[must_use]
    pub fn from_env() -> Self {
        let flag = |name: &str| flag_enabled(std::env::var(name).ok().as_deref());
        let personal_org_id = std::env::var("SPECTER_PERSONAL_ORG_ID")
            .ok()
            .and_then(|s| Uuid::parse_str(&s).ok())
            .unwrap_or(PERSONAL_ORG_ID);
        Self {
            personal_mode: flag("SPECTER_PERSONAL_MODE"),
            personal_org_id,
            remote_exec: flag("SPECTER_ALLOW_REMOTE_EXEC"),
            jwt_secret: std::env::var("SPECTER_JWT_SECRET")
                .ok()
                .filter(|s| !s.is_empty()),
            oidc_jwks_url: std::env::var("SPECTER_OIDC_JWKS_URL")
                .ok()
                .filter(|s| !s.is_empty()),
            oidc_issuer: std::env::var("SPECTER_OIDC_ISSUER")
                .ok()
                .filter(|s| !s.is_empty()),
            oidc_audience: std::env::var("SPECTER_OIDC_AUDIENCE")
                .ok()
                .filter(|s| !s.is_empty()),
            jwks_cache: Arc::new(RwLock::new(None)),
        }
    }

    #[tracing::instrument(level = "debug", skip_all)]
    async fn fetch_jwks(&self, url: &str) -> Result<JwkSet, AuthError> {
        {
            let guard = self.jwks_cache.read().await;
            if let Some((ts, ref set)) = *guard
                && ts.elapsed() < Duration::from_secs(300)
            {
                return Ok(set.clone());
            }
        }
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| AuthError::InvalidToken(e.to_string()))?;
        let resp = client
            .get(url)
            .send()
            .await
            .map_err(|e| AuthError::InvalidToken(format!("JWKS fetch failed: {e}")))?;
        let set: JwkSet = resp
            .json()
            .await
            .map_err(|e| AuthError::InvalidToken(format!("JWKS parse failed: {e}")))?;
        *self.jwks_cache.write().await = Some((Instant::now(), set.clone()));
        Ok(set)
    }
}

#[derive(Debug, Deserialize)]
struct Claims {
    sub: String,
    org_id: Option<String>,
    role: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error("missing or invalid Authorization header")]
    MissingAuth,
    #[error("invalid JWT token: {0}")]
    InvalidToken(String),
    #[error("invalid org_id claim")]
    InvalidOrgId,
}

/// Authenticate an HTTP request synchronously (HS256 + personal solo mode).
pub fn authenticate(headers: &HeaderMap, cfg: &AuthConfig) -> Result<TenantContext, AuthError> {
    if let Some(auth_val) = headers.get("authorization").and_then(|v| v.to_str().ok())
        && let Some(token) = auth_val.strip_prefix("Bearer ").map(str::trim)
        && let Some(secret) = &cfg.jwt_secret
    {
        let mut validation = Validation::new(Algorithm::HS256);
        validation.validate_exp = true;
        let key = DecodingKey::from_secret(secret.as_bytes())
            .map_err(|e| AuthError::InvalidToken(e.to_string()))?;
        let data = decode::<Claims>(token, &key, &validation)
            .map_err(|e| AuthError::InvalidToken(e.to_string()))?;
        return claims_to_ctx(data.claims, cfg.personal_org_id);
    }

    if cfg.personal_mode {
        let actor_role = headers
            .get("x-specter-dev-role")
            .and_then(|v| v.to_str().ok())
            .and_then(Role::parse)
            .unwrap_or(Role::Owner);
        return Ok(TenantContext {
            org_id: cfg.personal_org_id,
            actor_id: "personal-owner".to_string(),
            actor_role,
        });
    }

    Err(AuthError::MissingAuth)
}

/// Full async authenticator supporting OIDC/JWKS (RS256/ES256) in addition to HS256 & personal mode.
#[tracing::instrument(level = "trace", skip_all)]
pub async fn authenticate_async(
    headers: &HeaderMap,
    cfg: &AuthConfig,
) -> Result<TenantContext, AuthError> {
    if let Some(auth_val) = headers.get("authorization").and_then(|v| v.to_str().ok())
        && let Some(token) = auth_val.strip_prefix("Bearer ").map(str::trim)
        && let Some(jwks_url) = &cfg.oidc_jwks_url
    {
        let header = decode_header(token).map_err(|e| AuthError::InvalidToken(e.to_string()))?;
        let jwks = cfg.fetch_jwks(jwks_url).await?;
        let jwk = match header.kid.as_deref() {
            Some(kid) => jwks
                .find(kid)
                .ok_or_else(|| AuthError::InvalidToken(format!("JWKS kid '{kid}' not found")))?,
            None => jwks
                .keys
                .first()
                .ok_or_else(|| AuthError::InvalidToken("empty JWKS".into()))?,
        };
        let key = DecodingKey::from_jwk(jwk).map_err(|e| AuthError::InvalidToken(e.to_string()))?;
        let mut validation = Validation::new(header.alg);
        validation.validate_exp = true;
        if let Some(iss) = &cfg.oidc_issuer {
            validation.set_issuer(&[iss]);
        }
        if let Some(aud) = &cfg.oidc_audience {
            validation.set_audience(&[aud]);
        }
        let data = decode::<Claims>(token, &key, &validation)
            .map_err(|e| AuthError::InvalidToken(e.to_string()))?;
        return claims_to_ctx(data.claims, cfg.personal_org_id);
    }
    authenticate(headers, cfg)
}

fn claims_to_ctx(claims: Claims, default_org: Uuid) -> Result<TenantContext, AuthError> {
    let org_id = match claims.org_id {
        Some(ref s) => Uuid::parse_str(s).map_err(|_| AuthError::InvalidOrgId)?,
        None => default_org,
    };
    let role = claims
        .role
        .as_deref()
        .and_then(Role::parse)
        .unwrap_or(Role::Engineer);
    Ok(TenantContext {
        org_id,
        actor_id: claims.sub,
        actor_role: role,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn security_switches_are_off_unless_explicitly_enabled() {
        for raw in [None, Some(""), Some("false"), Some("0"), Some("maybe")] {
            assert!(!flag_enabled(raw), "{raw:?}");
        }
        assert!(flag_enabled(Some(" TRUE ")));
    }

    #[test]
    fn missing_token_is_rejected_when_a_jwt_secret_is_set() {
        let cfg = AuthConfig::hs256("test-secret");
        assert!(authenticate(&HeaderMap::new(), &cfg).is_err());
        assert!(!cfg.exec_allowed());
    }

    #[test]
    fn parses_jwks_json_document() {
        let raw = r#"{"keys":[{"kty":"RSA","kid":"k1","use":"sig","alg":"RS256","n":"AQAB","e":"AQAB"}]}"#;
        let parsed: JwkSet = serde_json::from_str(raw).unwrap();
        assert!(parsed.find("k1").is_some());
    }
}
