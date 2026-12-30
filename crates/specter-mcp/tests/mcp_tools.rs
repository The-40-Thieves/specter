//! Direct integration tests invoking `SpecterMcpServer` tool handlers end-to-end.

use serde_json::json;
use specter_mcp::{SpecterMcpServer, SpecterMcpState};

#[test]
fn standalone_mcp_server_initializes_cleanly() {
    let srv = SpecterMcpServer::new(SpecterMcpState::standalone());
    let dbg = format!("{srv:?}");
    assert!(dbg.contains("SpecterMcpServer"));
    assert!(dbg.contains("has_db: false"));
}

#[tokio::test]
async fn analyzer_and_policy_pipelines_callable_standalone() {
    let report = specter_analyzer::scan_repository(std::path::Path::new(".")).unwrap();
    assert!(report.overall_score > 0.0);
    let kg = specter_analyzer::analyze_knowledge_graph(std::path::Path::new("."));
    assert!(kg.node_count > 0);
    let veil = specter_core::veil::veil_process(
        "alice@example.com",
        specter_core::veil::VeilMode::Reversible,
    );
    assert_eq!(veil.action, specter_core::veil::VeilAction::Tokenize);
    let rb = specter_llm::run_review_board(
        "architecture",
        &json!({
            "summary": "Modular multi-tenant architecture with timeouts",
            "options": [{ "id": "opt-1" }],
            "security": { "auth_required": true, "tenant_isolation": true },
            "governance": { "audit_logging": true },
            "api": { "explicit_timeouts": true },
            "validation": "schema"
        }),
    );
    assert_eq!(rb.verdict, "approve");
}
