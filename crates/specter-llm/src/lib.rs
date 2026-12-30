//! Provider-agnostic BYOK LLM Router supporting Gemini, Anthropic Claude, OpenAI,
//! xAI Grok, Qwen, Moonshot, OpenAI-compatible local servers (Ollama/vLLM/LiteLLM),
//! and deterministic offline Mock mode.
//! Every call passes through always-on SpecterVeil and records SHA-256 prompt/output digests.

pub mod acp_runner;
pub mod coding_agent;
mod mock;
pub mod review_board;
pub mod worktree;

pub use acp_runner::{AcpRunConfig, AcpRunOutput, build_acp_request_frames, run_acp_session};
pub use coding_agent::{
    CodingAgentRequest, CodingAgentResult, WorkOrderBatchNode, compute_batch_execution_layers,
    run_work_order_agent,
};
pub use review_board::{BoardMemberVote, ReviewBoardReport, run_review_board};
pub use worktree::{
    WorktreeHandle, commit_and_optional_pr, create_isolated_worktree,
    create_isolated_worktree_within, remove_isolated_worktree, run_verify_in_worktree,
};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specter_core::{
    Stage,
    veil::{VeilMode, veil_process},
};
use specter_jcs::sha256_hex_bytes;
use std::time::{Duration, Instant};

#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("HTTP request error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("provider error ({provider}): {message}")]
    Provider { provider: String, message: String },
    #[error("invalid configuration: {0}")]
    Config(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmProviderKind {
    Mock,
    Gemini,
    Anthropic,
    OpenAi,
    Grok,
    Qwen,
    Moonshot,
    OpenAiCompatible,
}

/// Configuration shared by explicit selection and automatic key discovery.
/// Order matters for providers that opt into discovery.
struct ProviderDefaults {
    provider: LlmProviderKind,
    names: &'static [&'static str],
    key_env: &'static str,
    model_env: &'static str,
    model: &'static str,
    base_url: Option<&'static str>,
    auto: bool,
}

const PROVIDERS: &[ProviderDefaults] = &[
    ProviderDefaults {
        provider: LlmProviderKind::Gemini,
        names: &["gemini", "google"],
        key_env: "GEMINI_API_KEY",
        model_env: "GEMINI_MODEL",
        model: "gemini-3.5-flash-lite",
        base_url: None,
        auto: true,
    },
    ProviderDefaults {
        provider: LlmProviderKind::Anthropic,
        names: &["anthropic", "claude"],
        key_env: "ANTHROPIC_API_KEY",
        model_env: "ANTHROPIC_MODEL",
        model: "claude-sonnet-4-20250514",
        base_url: None,
        auto: true,
    },
    ProviderDefaults {
        provider: LlmProviderKind::OpenAi,
        names: &["openai", "chatgpt", "codex"],
        key_env: "OPENAI_API_KEY",
        model_env: "OPENAI_MODEL",
        model: "gpt-4.1",
        base_url: None,
        auto: true,
    },
    ProviderDefaults {
        provider: LlmProviderKind::Grok,
        names: &["grok", "xai"],
        key_env: "XAI_API_KEY",
        model_env: "XAI_MODEL",
        model: "grok-4",
        base_url: Some("https://api.x.ai/v1"),
        auto: true,
    },
    ProviderDefaults {
        provider: LlmProviderKind::Qwen,
        names: &["qwen", "alibaba"],
        key_env: "DASHSCOPE_API_KEY",
        model_env: "QWEN_MODEL",
        model: "qwen-max",
        base_url: Some("https://dashscope-intl.aliyuncs.com/compatible-mode/v1"),
        auto: false,
    },
    ProviderDefaults {
        provider: LlmProviderKind::Moonshot,
        names: &["moonshot", "kimi"],
        key_env: "MOONSHOT_API_KEY",
        model_env: "MOONSHOT_MODEL",
        model: "moonshot-v1-128k",
        base_url: Some("https://api.moonshot.ai/v1"),
        auto: false,
    },
    ProviderDefaults {
        provider: LlmProviderKind::OpenAiCompatible,
        names: &["openai_compatible", "ollama", "vllm", "litellm"],
        key_env: "OPENAI_COMPAT_API_KEY",
        model_env: "OPENAI_COMPAT_MODEL",
        model: "qwen2.5-coder:14b",
        base_url: None,
        auto: false,
    },
];

fn defaults(raw: &str) -> Option<&'static ProviderDefaults> {
    let name = raw.trim();
    PROVIDERS
        .iter()
        .find(|p| p.names.iter().any(|alias| name.eq_ignore_ascii_case(alias)))
}

impl LlmProviderKind {
    /// Parse canonical provider names and command-line aliases.
    pub fn parse(raw: &str) -> Self {
        defaults(raw).map_or(Self::Mock, |p| p.provider)
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        PROVIDERS
            .iter()
            .find(|p| p.provider == self)
            .map_or("mock", |p| p.names[0])
    }
}

/// Provider selection and connection settings for a single routing attempt.
#[derive(Clone)]
pub struct LlmConfig {
    pub provider: LlmProviderKind,
    pub model: String,
    /// Provider credential. Keep it out of request diagnostics.
    pub api_key: Option<String>,
    pub base_url: Option<String>,
}

impl std::fmt::Debug for LlmConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LlmConfig")
            .field("provider", &self.provider)
            .field("model", &self.model)
            .field("has_api_key", &self.api_key.is_some())
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl LlmConfig {
    /// Auto-selects the configured BYOK provider from env vars, falling back to `mock`.
    #[must_use]
    pub fn from_env() -> Self {
        Self::resolve(|key| std::env::var(key).ok())
    }

    // Use an injected reader so tests never modify process-wide environment variables.
    fn resolve(read: impl Fn(&str) -> Option<String>) -> Self {
        if let Some(explicit) = read("SPECTER_LLM_PROVIDER") {
            let Some(p) = defaults(&explicit) else {
                return Self::mock();
            };
            return Self {
                provider: p.provider,
                model: read(p.model_env).unwrap_or_else(|| p.model.to_string()),
                api_key: read(p.key_env),
                base_url: if p.provider == LlmProviderKind::OpenAiCompatible {
                    read("OPENAI_COMPAT_BASE_URL")
                } else {
                    p.base_url.map(str::to_owned)
                },
            };
        }

        // Discovery uses the default model even when a provider override exists.
        PROVIDERS
            .iter()
            .filter(|p| p.auto)
            .find_map(|p| {
                let key = read(p.key_env).filter(|key| !key.is_empty())?;
                Some(Self {
                    provider: p.provider,
                    model: p.model.to_owned(),
                    api_key: Some(key),
                    base_url: p.base_url.map(str::to_owned),
                })
            })
            .unwrap_or_else(Self::mock)
    }

    #[must_use]
    pub fn mock() -> Self {
        Self {
            provider: LlmProviderKind::Mock,
            model: "specter-deterministic-v1".into(),
            api_key: None,
            base_url: None,
        }
    }
}

/// Stage result with provenance for the provider that actually supplied it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedStageOutput {
    pub title: String,
    pub content_json: Value,
    /// Markdown after output masking.
    pub content_md: String,
    pub provider: String,
    pub model: String,
    /// Digest of the composed prompt after processing the user input and context.
    pub prompt_sha256: String,
    /// Digest of the returned Markdown bytes.
    pub output_sha256: String,
    pub input_tokens: i32,
    pub output_tokens: i32,
    /// Elapsed milliseconds for this successful attempt, including masking.
    /// Use the outer failover span for time spent on earlier attempts.
    pub latency_ms: i32,
}

/// Reusable provider client with per-request and connection timeouts.
#[derive(Clone, Debug)]
pub struct LlmRouter {
    config: LlmConfig,
    http: reqwest::Client,
}

impl LlmRouter {
    pub fn new(config: LlmConfig) -> Result<Self, LlmError> {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(90))
            .build()?;
        Ok(Self { config, http })
    }

    #[must_use]
    pub fn config(&self) -> &LlmConfig {
        &self.config
    }

    /// Generate a structured spec artifact for `stage`, passing prompt & output through SpecterVeil.
    #[tracing::instrument(level = "debug", skip_all, fields(provider = self.config.provider.as_str(), stage = stage.as_str()))]
    pub async fn generate_stage(
        &self,
        project_name: &str,
        stage: Stage,
        user_prompt: &str,
        upstream_context: &str,
    ) -> Result<GeneratedStageOutput, LlmError> {
        let start = Instant::now();
        let safe_prompt = veil_process(user_prompt, VeilMode::Reversible).transformed;
        let safe_context = veil_process(upstream_context, VeilMode::Reversible).transformed;
        let composed_prompt = format!(
            "Project: {project_name}\nStage: {}\n\nUpstream Context:\n{safe_context}\n\nRequest:\n{safe_prompt}",
            stage.as_str()
        );
        let prompt_sha256 = sha256_hex_bytes(composed_prompt.as_bytes());

        let (title, content_json, raw_md, in_tok, out_tok) = match self.config.provider {
            LlmProviderKind::Mock => {
                let (t, j, m) = mock::mock_stage_artifact(project_name, stage, &safe_prompt);
                let out_len = m.len() as i32 / 4;
                (t, j, m, (composed_prompt.len() as i32) / 4, out_len)
            }
            LlmProviderKind::Gemini => {
                let key = self
                    .config
                    .api_key
                    .as_deref()
                    .ok_or_else(|| LlmError::Config("GEMINI_API_KEY is missing".into()))?;
                let text = self.call_gemini(key, &composed_prompt).await?;
                wrap_live_output(project_name, stage, &safe_prompt, text)
            }
            LlmProviderKind::Anthropic => {
                let key = self
                    .config
                    .api_key
                    .as_deref()
                    .ok_or_else(|| LlmError::Config("ANTHROPIC_API_KEY is missing".into()))?;
                let text = self.call_anthropic(key, &composed_prompt).await?;
                wrap_live_output(project_name, stage, &safe_prompt, text)
            }
            LlmProviderKind::OpenAi
            | LlmProviderKind::Grok
            | LlmProviderKind::Qwen
            | LlmProviderKind::Moonshot
            | LlmProviderKind::OpenAiCompatible => {
                let base = self
                    .config
                    .base_url
                    .as_deref()
                    .unwrap_or("https://api.openai.com/v1");
                let text = self
                    .call_openai_compat(base, self.config.api_key.as_deref(), &composed_prompt)
                    .await?;
                wrap_live_output(project_name, stage, &safe_prompt, text)
            }
        };

        let content_md = veil_process(&raw_md, VeilMode::Reversible).transformed;
        let output_sha256 = sha256_hex_bytes(content_md.as_bytes());
        let latency_ms = start.elapsed().as_millis() as i32;
        tracing::debug!(
            input_tokens = in_tok,
            output_tokens = out_tok,
            latency_ms,
            "Stage generated"
        );
        Ok(GeneratedStageOutput {
            title,
            content_json,
            content_md,
            provider: self.config.provider.as_str().to_string(),
            model: self.config.model.clone(),
            prompt_sha256,
            output_sha256,
            input_tokens: in_tok,
            output_tokens: out_tok,
            latency_ms,
        })
    }

    /// Generate with automatic provider failover chain (falls back to next configured provider or deterministic mock).
    #[tracing::instrument(level = "debug", skip_all, fields(fallback_count = fallbacks.len()))]
    pub async fn generate_with_failover(
        &self,
        fallbacks: &[LlmConfig],
        project_name: &str,
        stage: Stage,
        user_prompt: &str,
        upstream_context: &str,
    ) -> Result<GeneratedStageOutput, LlmError> {
        if let Ok(out) = self
            .generate_stage(project_name, stage, user_prompt, upstream_context)
            .await
        {
            return Ok(out);
        }
        tracing::warn!(
            provider = self.config.provider.as_str(),
            stage = stage.as_str(),
            "Primary generation failed"
        );
        for cfg in fallbacks {
            if let Ok(router) = Self::new(cfg.clone())
                && let Ok(out) = router
                    .generate_stage(project_name, stage, user_prompt, upstream_context)
                    .await
            {
                return Ok(out);
            }
            tracing::warn!(
                provider = cfg.provider.as_str(),
                stage = stage.as_str(),
                "Fallback generation failed"
            );
        }
        tracing::warn!(
            stage = stage.as_str(),
            "Providers exhausted, using deterministic mock"
        );
        let mock_router = Self::new(LlmConfig::mock())?;
        mock_router
            .generate_stage(project_name, stage, user_prompt, upstream_context)
            .await
    }

    #[tracing::instrument(level = "debug", skip_all)]
    async fn call_gemini(&self, api_key: &str, prompt: &str) -> Result<String, LlmError> {
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:generateContent",
            self.config.model
        );
        let resp = self
            .http
            .post(&url)
            .header("x-goog-api-key", api_key)
            .json(&json!({ "contents": [{ "parts": [{ "text": prompt }] }] }))
            .send()
            .await?;
        let status = resp.status();
        let body: Value = resp.json().await?;
        if !status.is_success() {
            return Err(LlmError::Provider {
                provider: "gemini".into(),
                message: format!("{status}: {body}"),
            });
        }
        Ok(body
            .pointer("/candidates/0/content/parts/0/text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string())
    }

    #[tracing::instrument(level = "debug", skip_all)]
    async fn call_anthropic(&self, api_key: &str, prompt: &str) -> Result<String, LlmError> {
        let resp = self.http.post("https://api.anthropic.com/v1/messages")
            .header("x-api-key", api_key).header("anthropic-version", "2023-06-01")
            .json(&json!({ "model": self.config.model, "max_tokens": 2048, "messages": [{ "role": "user", "content": prompt }] }))
            .send().await?;
        let status = resp.status();
        let body: Value = resp.json().await?;
        if !status.is_success() {
            return Err(LlmError::Provider {
                provider: "anthropic".into(),
                message: format!("{status}: {body}"),
            });
        }
        Ok(body
            .pointer("/content/0/text")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string())
    }

    #[tracing::instrument(level = "debug", skip_all)]
    async fn call_openai_compat(
        &self,
        base_url: &str,
        api_key: Option<&str>,
        prompt: &str,
    ) -> Result<String, LlmError> {
        let url = format!("{}/chat/completions", base_url.trim_end_matches('/'));
        let mut req = self.http.post(&url).json(&json!({
            "model": self.config.model,
            "messages": [{ "role": "user", "content": prompt }],
        }));
        if let Some(key) = api_key {
            req = req.bearer_auth(key);
        }
        let resp = req.send().await?;
        let status = resp.status();
        let body: Value = resp.json().await?;
        if !status.is_success() {
            return Err(LlmError::Provider {
                provider: self.config.provider.as_str().into(),
                message: format!("{status}: {body}"),
            });
        }
        Ok(body
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string())
    }
}

fn wrap_live_output(
    project_name: &str,
    stage: Stage,
    prompt: &str,
    raw_text: String,
) -> (String, Value, String, i32, i32) {
    let (_, mut base_json, _) = mock::mock_stage_artifact(project_name, stage, prompt);
    if let Value::Object(ref mut map) = base_json {
        map.insert("llm_narrative".into(), Value::String(raw_text.clone()));
    }
    let title = format!("{} — {}", project_name, stage.as_str().replace('_', " "));
    (
        title,
        base_json,
        raw_text.clone(),
        (prompt.len() / 4) as i32,
        (raw_text.len() / 4) as i32,
    )
}

#[cfg(test)]
mod config_tests {
    use super::*;

    #[test]
    fn explicit_aliases_and_defaults_agree() {
        for p in PROVIDERS {
            for alias in p.names {
                let cfg = LlmConfig::resolve(|k| {
                    (k == "SPECTER_LLM_PROVIDER").then(|| alias.to_uppercase())
                });
                assert_eq!(cfg.provider, p.provider);
                assert_eq!(LlmProviderKind::parse(alias), p.provider);
                assert_eq!(cfg.provider.as_str(), p.names[0]);
                assert_eq!(cfg.model, p.model);
                assert_eq!(cfg.base_url.as_deref(), p.base_url);
                assert!(cfg.api_key.is_none());
            }
        }
        let custom = LlmConfig::resolve(|k| {
            [
                ("SPECTER_LLM_PROVIDER", " ollama "),
                ("OPENAI_COMPAT_MODEL", "custom"),
                ("OPENAI_COMPAT_BASE_URL", "http://localhost:11434"),
            ]
            .into_iter()
            .find(|(key, _)| *key == k)
            .map(|(_, v)| v.to_string())
        });
        assert_eq!(custom.model, "custom");
        assert_eq!(custom.base_url.as_deref(), Some("http://localhost:11434"));
    }

    #[test]
    fn discovery_respects_priority_and_opt_in() {
        let available = |key: &str| {
            ["OPENAI_API_KEY", "ANTHROPIC_API_KEY", "ANTHROPIC_MODEL"]
                .contains(&key)
                .then(|| key.to_owned())
        };
        let automatic = LlmConfig::resolve(available);
        assert_eq!(automatic.provider, LlmProviderKind::Anthropic);
        assert_eq!(automatic.model, "claude-sonnet-4-20250514");
        let unknown = LlmConfig::resolve(|k| {
            (k == "SPECTER_LLM_PROVIDER")
                .then(|| "unknown".to_string())
                .or_else(|| available(k))
        });
        assert_eq!(unknown.provider, LlmProviderKind::Mock);
        let disabled = LlmConfig::resolve(|k| (k == "MOONSHOT_API_KEY").then(|| k.to_owned()));
        assert_eq!(disabled.provider, LlmProviderKind::Mock);
    }
}
