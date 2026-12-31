//! Specter core domain, stage-gated pipeline state machine, RTM DAG,
//! Ed25519 + DSSE/in-toto provenance, hash-chained audit ledger, and secret redaction.

pub mod agent_attestation;
pub mod catalog;
pub mod context;
pub mod domain;
pub mod enterprise_domain;
pub mod exec;
pub mod path_guard;
pub mod pipeline;
pub mod provenance;
pub mod redact;
pub mod rtm;
pub mod stage_contract;
pub mod text;
pub mod vault;
pub mod veil;

pub use agent_attestation::{
    AGENT_DECISION_PREDICATE_TYPE, AgentDecisionInput, TRANSPARENCY_BUNDLE_VERSION,
    TransparencyBundle, build_transparency_bundle, sign_agent_decision_attestation,
    verify_transparency_bundle,
};
pub use catalog::{
    FrameworkCoverage, IndustryFramework, ModernizationTemplate, builtin_industry_frameworks,
    builtin_modernization_templates, compute_framework_coverage,
};
pub use context::{AppContextSnapshot, approved_upstream_context, compile_app_context};
pub use domain::{
    Artifact, ArtifactLink, ArtifactStatus, AuditLedgerEntry, CommitProvenanceRecord,
    DbMigrationPlan, ExternalLink, GateApproval, GateDecision, GenerationMode, HitlChallenge,
    JourneyType, LlmInvocationRecord, ModelTier, ModernizationGoal, ModernizationPriority,
    Organization, PolicyEvaluation, Project, RepoScan, Role, Stage, TenantContext,
    WebAuthnCredential, WorkOrderStatus,
};
pub use enterprise_domain::{
    A2aAgent, AgentRunRecord, AppContextSnapshotRecord, CustomPolicy, CustomStage, CustomTemplate,
    InfraBlueprintSession, KbDocument, McpCatalogEntry, Roadmap, RoadmapItem, SectionComment,
    ServiceRecord, ShippingPipeline, Team, TenantSettings, VeilAuditRecord, WorkOrder,
};
pub use path_guard::{
    resolve_allowed_roots, validate_workspace_dir, validate_workspace_dir_within,
};
pub use pipeline::{
    PipelineError, StageRule, check_role_permission, check_stage_prerequisites, stage_rule,
};
pub use provenance::{
    ChainVerificationReport, DeliveryAttestationInput, DsseEnvelope, DsseSignature, Ed25519Signer,
    GateAttestationInput, InTotoStatement, ProvenanceError, compute_entry_hash,
    sign_delivery_attestation, sign_gate_attestation, verify_dsse_envelope, verify_ledger_chain,
};
pub use redact::{RedactionResult, has_potential_secret, redact_secrets};
pub use rtm::{RtmError, compute_stale_downstream, would_create_cycle};
pub use stage_contract::{stage_output_instructions, validate_stage_content};
pub use text::{escape_html, strip_jsonc_comments};
pub use vault::{TenantVault, VaultError};
pub use veil::{
    AgenticAttackCheck, DesignSecurityReport, VeilAction, VeilCounts, VeilMode, VeilResult,
    evaluate_design_security, veil_process, veil_rehydrate,
};
