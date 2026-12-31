use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

/// Default personal solo-mode organization UUID (exercises identical RLS/RBAC paths as SaaS).
pub const PERSONAL_ORG_ID: Uuid = Uuid::from_u128(1);

/// Verified per-request tenant context derived strictly from authenticated credentials.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TenantContext {
    pub org_id: Uuid,
    pub actor_id: String,
    pub actor_role: Role,
}

// Keep the database label, JSON spelling and schema in one declaration.
// Serde handles the inverse lookup so adding a variant cannot leave a stale parser.
macro_rules! wire_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $label:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
        pub enum $name {
            $(#[serde(rename = $label)] $variant,)+
        }

        impl $name {
            /// Canonical spelling for storage and API responses.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $label,)+
                }
            }
        }
    };
}

fn parse_label<T: serde::de::DeserializeOwned>(raw: &str) -> Option<T> {
    let label = raw.trim().to_ascii_lowercase();
    T::deserialize(serde::de::value::StrDeserializer::<serde::de::value::Error>::new(&label)).ok()
}

wire_enum! {
    /// Role used by the authorization layer. Unknown names must fail parsing.
    Role {
        Owner = "owner",
        ProductOwner = "product_owner",
        Architect = "architect",
        Security = "security",
        Engineer = "engineer",
        Platform = "platform",
        Viewer = "viewer",
    }
}

impl Role {
    /// Accept case-insensitive user input without changing the serialized spelling.
    pub fn parse(raw: &str) -> Option<Self> {
        parse_label(raw)
    }
}

wire_enum! {
    /// Workflow selected when creating a project.
    JourneyType {
        NewBuild = "new_build",
        Modernization = "modernization",
        DbMigration = "db_migration",
    }
}

impl JourneyType {
    /// Accept case-insensitive user input without changing the serialized spelling.
    pub fn parse(raw: &str) -> Option<Self> {
        parse_label(raw)
    }
}

wire_enum! {
    /// Pipeline stage names, including optional and legacy stages, declared in pipeline order.
    Stage {
        Assessment = "assessment",
        Intent = "intent",
        Brd = "brd",
        Prd = "prd",
        PrdSpec = "prd_spec",
        Architecture = "architecture",
        UiDesign = "ui_design",
        UserStories = "user_stories",
        QaTests = "qa_tests",
        AppContext = "app_context",
    }
}

impl Stage {
    /// Default journey order. Optional stages remain valid for explicit requests.
    pub const ALL_CANONICAL: [Stage; 7] = [
        Stage::Assessment,
        Stage::Intent,
        Stage::PrdSpec,
        Stage::Architecture,
        Stage::UserStories,
        Stage::QaTests,
        Stage::AppContext,
    ];

    /// Accept case-insensitive user input without changing the serialized spelling.
    pub fn parse(raw: &str) -> Option<Self> {
        parse_label(raw)
    }
}

wire_enum! {
    /// Requested latency and capability tier for model selection.
    ModelTier {
        Premium = "premium",
        Standard = "standard",
        Fast = "fast",
    }
}

impl ModelTier {
    /// Unknown or empty preferences use the standard tier.
    pub fn parse(raw: &str) -> Self {
        parse_label(raw).unwrap_or(Self::Standard)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GenerationMode {
    Quick,
    InDepth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModernizationGoal {
    BugFix,
    Enhancement,
    Feature,
    MultiFeature,
    FullBuild,
    Modernization,
    SecurityRemediation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModernizationPriority {
    ModernizeFirst,
    FeaturesFirst,
    Parallel,
}

wire_enum! {
    /// Lifecycle state of an executable work order.
    WorkOrderStatus {
        Open = "open",
        InProgress = "in_progress",
        InReview = "in_review",
        Completed = "completed",
        Blocked = "blocked",
    }
}

wire_enum! {
    /// Review and revision state of a single artifact.
    ArtifactStatus {
        Draft = "draft",
        InReview = "in_review",
        Approved = "approved",
        Rejected = "rejected",
        Stale = "stale",
        Superseded = "superseded",
    }
}

wire_enum! {
    /// Human decision recorded at an approval gate.
    GateDecision {
        Approved = "approved",
        Rejected = "rejected",
    }
}

/// Tenant boundary shared by projects, credentials and audit events.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Organization {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub plan: String,
    pub created_at: DateTime<Utc>,
}

/// Persistent workspace settings shared by all stages of a journey.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: Uuid,
    pub org_id: Uuid,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub journey_type: String,
    pub repo_url: Option<String>,
    /// Repository branch used when no revision is selected.
    pub default_branch: String,
    /// Names of packs selected for this project's governance checks.
    pub active_policy_packs: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A single revision of a stage output. Several revisions can share a stage.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Artifact {
    pub id: Uuid,
    pub org_id: Uuid,
    pub project_id: Uuid,
    pub stage: String,
    pub version: i32,
    pub status: String,
    pub title: String,
    /// Structured output used by downstream code and policy evaluation.
    pub content_json: Value,
    /// Human-readable rendering retained alongside the structured output.
    pub content_md: String,
    pub content_sha256: String,
    /// Selection made when a stage presents alternatives.
    pub selected_option_id: Option<String>,
    /// Earlier revision of this artifact. Cross-stage dependencies use `ArtifactLink`.
    pub parent_revision_id: Option<Uuid>,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
}

/// Directed traceability relation between two artifact revisions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactLink {
    pub id: Uuid,
    pub org_id: Uuid,
    pub project_id: Uuid,
    pub source_artifact_id: Uuid,
    pub target_artifact_id: Uuid,
    pub relation: String,
    /// Indicates a downstream dependency that needs review after an upstream change.
    pub is_stale: bool,
    pub created_at: DateTime<Utc>,
}

/// Persisted result of running a pack bundle against one input.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyEvaluation {
    pub id: Uuid,
    pub org_id: Uuid,
    pub project_id: Uuid,
    pub artifact_id: Option<Uuid>,
    /// Identifies the evaluated pack set independently of its input.
    pub pack_bundle_sha256: String,
    /// Identifies the canonical input used for this evaluation.
    pub input_sha256: String,
    /// Verdict recorded at evaluation time. A policy change requires a new evaluation.
    pub passed: bool,
    pub violations: Value,
    pub warnings: Value,
    pub evaluated_at: DateTime<Utc>,
}

/// Signed decision for a specific artifact version, including rejections.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GateApproval {
    pub id: Uuid,
    pub org_id: Uuid,
    pub project_id: Uuid,
    pub artifact_id: Uuid,
    pub stage: String,
    pub decision: String,
    pub actor_id: String,
    /// Role recorded at decision time, which can differ from the actor's current role.
    pub actor_role: String,
    /// Links the decision to its policy evidence when available.
    pub policy_eval_id: Option<Uuid>,
    /// Digest of the content covered by the decision.
    pub content_sha256: String,
    pub attestation_dsse: Value,
    /// Identifier of the verification key for this signature.
    pub ed25519_key_id: String,
    pub signature_hex: String,
    pub rationale: String,
    pub created_at: DateTime<Utc>,
}

/// Tenant-scoped audit event. Use sequence order when following the chain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditLedgerEntry {
    pub seq: i64,
    pub id: Uuid,
    pub org_id: Uuid,
    /// Absent for events whose scope is the organization.
    pub project_id: Option<Uuid>,
    pub event_type: String,
    pub actor_id: String,
    pub payload_json: Value,
    /// Link to the preceding entry in the chain.
    pub prev_hash: String,
    /// Digest retained for comparison when verifying the ledger.
    pub entry_hash: String,
    pub created_at: DateTime<Utc>,
}

/// Historical project scan. The working tree may have changed since capture.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepoScan {
    pub id: Uuid,
    pub org_id: Uuid,
    pub project_id: Uuid,
    pub repo_ref: String,
    /// Optional revision supplied with the scan. Local scans can omit it.
    pub commit_sha: Option<String>,
    pub overall_score: f32,
    pub nist_grade: String,
    pub dimensions_json: Value,
    pub findings_json: Value,
    /// Includes the scan metrics and any supplementary report sections stored by the API.
    pub metrics_json: Value,
    pub scanned_at: DateTime<Utc>,
}

/// Generated migration proposal with optional evidence from a trial run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DbMigrationPlan {
    pub id: Uuid,
    pub org_id: Uuid,
    pub project_id: Uuid,
    pub source_dialect: String,
    pub target_dialect: String,
    pub schema_ast_json: Value,
    /// Translation risks identified while mapping source types and objects.
    pub diff_risks_json: Value,
    pub generated_ddl: String,
    /// Generated reverse statements for review before deployment.
    pub rollback_ddl: String,
    pub dry_run_status: String,
    /// Present for runs associated with a database branch.
    pub dry_run_branch_id: Option<String>,
    /// Backend-specific outcome. A missing receipt provides no evidence of success.
    pub dry_run_receipt: Option<Value>,
    pub created_at: DateTime<Utc>,
}

/// Per-invocation timing and usage with digests in place of message content.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmInvocationRecord {
    pub id: Uuid,
    pub org_id: Uuid,
    pub project_id: Option<Uuid>,
    pub artifact_id: Option<Uuid>,
    pub provider: String,
    pub model: String,
    pub prompt_sha256: String,
    pub output_sha256: String,
    pub input_tokens: i32,
    pub output_tokens: i32,
    /// Elapsed milliseconds for the recorded invocation.
    pub latency_ms: i32,
    pub created_at: DateTime<Utc>,
}

/// Public credential metadata associated with one actor in a tenant.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebAuthnCredential {
    pub id: Uuid,
    pub org_id: Uuid,
    pub actor_id: String,
    /// Authenticator identifier, distinct from the database row ID.
    pub credential_id: String,
    pub public_key_hex: String,
    pub algorithm: String,
    pub sign_count: i64,
    pub label: String,
    pub created_at: DateTime<Utc>,
}

/// Time-limited challenge bound to an actor and artifact digest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HitlChallenge {
    pub id: Uuid,
    pub org_id: Uuid,
    pub artifact_id: Uuid,
    pub actor_id: String,
    pub content_sha256: String,
    pub challenge_b64: String,
    pub expires_at: DateTime<Utc>,
    /// An absent timestamp still requires checking the expiry time.
    pub consumed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

/// Attested association of a story and agent session with a repository commit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitProvenanceRecord {
    pub id: Uuid,
    pub org_id: Uuid,
    pub project_id: Uuid,
    pub artifact_id: Option<Uuid>,
    pub story_id: String,
    pub agent_name: String,
    /// Identifier from the originating runner for cross-system correlation.
    pub external_session_id: String,
    pub repo_ref: String,
    pub commit_sha: String,
    pub pr_url: Option<String>,
    /// File inventory supplied when the mapping was recorded.
    pub files_touched: Value,
    pub attestation_dsse: Value,
    /// Actor who submitted the mapping, distinct from the named agent.
    pub recorded_by: String,
    pub recorded_at: DateTime<Utc>,
}

/// Project mapping to a provider-specific object and its last known sync state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalLink {
    pub id: Uuid,
    pub org_id: Uuid,
    pub project_id: Uuid,
    pub artifact_id: Option<Uuid>,
    pub provider: String,
    pub external_id: String,
    pub external_url: String,
    pub sync_status: String,
    pub last_synced_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_round_trip_without_changing_the_canonical_journey() {
        for label in [
            "assessment",
            "intent",
            "brd",
            "prd",
            "prd_spec",
            "architecture",
            "ui_design",
            "user_stories",
            "qa_tests",
            "app_context",
        ] {
            let stage = Stage::parse(&format!(" {} ", label.to_uppercase())).unwrap();
            assert_eq!(stage.as_str(), label);
            assert_eq!(serde_json::to_value(stage).unwrap(), label);
        }
        assert_eq!(
            Stage::ALL_CANONICAL.map(Stage::as_str),
            [
                "assessment",
                "intent",
                "prd_spec",
                "architecture",
                "user_stories",
                "qa_tests",
                "app_context"
            ]
        );
        assert_eq!(Stage::parse(""), None);
        assert_eq!(
            JourneyType::parse("Db_Migration"),
            Some(JourneyType::DbMigration)
        );
        assert_eq!(JourneyType::parse("other"), None);
        assert_eq!(ModelTier::parse("other"), ModelTier::Standard);
    }

    #[test]
    fn role_parser_rejects_unknown_names_and_json_values() {
        assert_eq!(Role::parse(" Product_OWNER "), Some(Role::ProductOwner));
        assert_eq!(Role::parse("administrator"), None);
        assert_eq!(Role::parse("\"owner\""), None);
        assert_eq!(Role::parse("0"), None);
    }
}
