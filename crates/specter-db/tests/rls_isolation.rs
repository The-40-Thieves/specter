//! Live PostgreSQL 17 RLS & immutability integration test.
//! Requires a test database. Applies migrations and writes test tenants.
//! Uses the Compose defaults unless DATABASE_ADMIN_URL and DATABASE_URL are set.

use serde_json::json;
use specter_core::{Role, TenantContext};
use specter_db::SpecterDb;
use uuid::Uuid;

#[tokio::test(flavor = "multi_thread")]
async fn enforces_cross_tenant_rls_and_append_only_audit_ledger() {
    let admin_url = std::env::var("DATABASE_ADMIN_URL").unwrap_or_else(|_| {
        "postgres://specter_admin:specter_dev_admin_pw@127.0.0.1:5439/specter".into()
    });
    let app_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| {
        "postgres://specter_app:specter_dev_app_pw@127.0.0.1:5439/specter".into()
    });

    let admin_db = SpecterDb::connect(&admin_url, 2).await.expect(
        "admin Postgres connect failed — ensure Docker Compose specter-postgres is running on 5439",
    );
    admin_db.run_migrations().await.expect("migrations failed");

    let org_a = Uuid::now_v7();
    let org_b = Uuid::now_v7();
    admin_db
        .ensure_org_admin(
            org_a,
            &format!("org-a-{}", org_a.simple()),
            "Org A",
            "enterprise",
        )
        .await
        .unwrap();
    admin_db
        .ensure_org_admin(
            org_b,
            &format!("org-b-{}", org_b.simple()),
            "Org B",
            "enterprise",
        )
        .await
        .unwrap();

    let app_db = SpecterDb::connect(&app_url, 4)
        .await
        .expect("app role connect failed");
    let ctx_a = TenantContext {
        org_id: org_a,
        actor_id: "alice".into(),
        actor_role: Role::Owner,
    };
    let ctx_b = TenantContext {
        org_id: org_b,
        actor_id: "bob".into(),
        actor_role: Role::Owner,
    };

    let proj_a = app_db
        .create_project(
            &ctx_a,
            "secret-alpha",
            "Secret Alpha",
            "Org A private",
            "new_build",
            None,
        )
        .await
        .unwrap();

    // Cross-tenant read MUST fail (invisible under FORCE ROW LEVEL SECURITY).
    assert!(app_db.get_project(&ctx_b, proj_a.id).await.is_err());
    let b_projects = app_db.list_projects(&ctx_b, 50).await.unwrap();
    assert!(b_projects.iter().all(|p| p.id != proj_a.id));

    // Audit ledger chain verification must pass.
    let report = app_db.verify_audit_ledger(&ctx_a).await.unwrap();
    assert!(report.valid);
    assert!(report.entries_checked >= 1);

    // Direct UPDATE/DELETE on audit_ledger MUST be rejected by grant + trigger.
    let mut tx = app_db.begin_tenant_tx(&ctx_a).await.unwrap();
    let update_res =
        sqlx::query("UPDATE audit_ledger SET event_type = 'tampered' WHERE project_id = $1")
            .bind(proj_a.id)
            .execute(&mut *tx)
            .await;
    assert!(update_res.is_err(), "UPDATE on audit_ledger must fail");
    let _ = tx.rollback().await;

    // Verify unprivileged rolled-back dry-run passes on dedicated specter_dryrun schema.
    let receipt = specter_db::neon::dry_run_local_schema(
        &app_db,
        &["CREATE TABLE dryrun_check (id UUID PRIMARY KEY, payload JSONB NOT NULL);".to_string()],
    )
    .await
    .unwrap();
    assert!(receipt.passed, "error: {:?}", receipt.error);
    let stacked = specter_db::neon::dry_run_local_schema(
        &app_db,
        &["CREATE TABLE x (id INT); SELECT 1".to_string()],
    )
    .await
    .unwrap();
    assert!(!stacked.passed, "stacked statements must be rejected");

    // Concurrent appends must extend one chain rather than fork it.
    let appends: Vec<_> = (0..24)
        .map(|i| {
            let (db, ctx) = (app_db.clone(), ctx_a.clone());
            tokio::spawn(async move {
                db.append_audit_event(&ctx, None, "test.concurrent", &json!({ "i": i }))
                    .await
            })
        })
        .collect();
    for append in appends {
        append.await.unwrap().unwrap();
    }
    let report = app_db.verify_audit_ledger(&ctx_a).await.unwrap();
    assert!(report.valid, "{:?}", report.reason);

    // Verify Milestone 2 enterprise tables enforce strict FORCE RLS isolation.
    let cred_a = app_db
        .register_passkey(
            &ctx_a,
            &format!("cred-{}", Uuid::now_v7().simple()),
            &"aa".repeat(32),
            "ed25519",
            "Org A YubiKey",
        )
        .await
        .unwrap();
    assert!(
        app_db
            .get_passkey_by_credential_id(&ctx_b, &cred_a.credential_id)
            .await
            .is_err()
    );
    assert!(
        app_db
            .list_passkeys(&ctx_b)
            .await
            .unwrap()
            .iter()
            .all(|c| c.id != cred_a.id)
    );

    let cp_a = app_db
        .record_commit_provenance(
            &ctx_a,
            proj_a.id,
            None,
            "SPEC-001",
            "antigravity",
            "sess-123",
            "suavecito585/specter",
            "deadbeefcafebabe",
            None,
            &json!(["crates/specter-core/src/lib.rs"]),
            &json!({"payloadType": "application/vnd.in-toto+json"}),
        )
        .await
        .unwrap();
    assert!(
        app_db
            .list_commit_provenance(&ctx_b, proj_a.id)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        app_db
            .list_commit_provenance(&ctx_a, proj_a.id)
            .await
            .unwrap()[0]
            .id,
        cp_a.id
    );

    // Verify 0003 enterprise tables enforce RLS isolation + append-only SpecterVeil log.
    let wo_a = app_db
        .create_work_order(
            &ctx_a,
            &specter_db::NewWorkOrder {
                project_id: proj_a.id,
                artifact_id: None,
                code: "WO-001",
                epic: "Core",
                title: "Org A Secret Work Order",
                description: "Isolated by RLS",
                priority: "P0",
                depends_on: &json!([]),
                execution_layer: 0,
                acceptance_criteria: &json!(["Passes RLS"]),
            },
        )
        .await
        .unwrap();
    assert!(
        app_db
            .list_work_orders(&ctx_b, proj_a.id)
            .await
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        app_db.list_work_orders(&ctx_a, proj_a.id).await.unwrap()[0].id,
        wo_a.id
    );

    let svc_a = app_db
        .create_service(
            &ctx_a,
            &specter_db::NewService {
                team_id: None,
                slug: &format!("svc-{}", Uuid::now_v7().simple()),
                name: "Org A Service",
                description: "Private service",
                repo_urls: &json!([]),
                tech_spec_json: &json!({}),
                business_profile_json: &json!({}),
                cloud_provider: "gcp",
                monthly_cost_usd: 42.5,
            },
        )
        .await
        .unwrap();
    assert!(
        app_db
            .list_services(&ctx_b)
            .await
            .unwrap()
            .iter()
            .all(|s| s.id != svc_a.id)
    );

    let kb_a = app_db
        .create_kb_document(
            &ctx_a,
            &specter_db::NewKbDoc {
                team_id: None,
                title: "Org A KB",
                source_type: "upload",
                source_ref: "policy.md",
                content_md: "Private policy doc",
                priority: "mandatory",
                stage_scope: "all",
                folder: "compliance",
            },
        )
        .await
        .unwrap();
    assert!(
        app_db
            .list_kb_documents(&ctx_b)
            .await
            .unwrap()
            .iter()
            .all(|d| d.id != kb_a.id)
    );

    let ds_log = app_db
        .append_veil_log(
            &ctx_a,
            "llm_prompt",
            "mask",
            &"a".repeat(64),
            &"b".repeat(64),
            &json!({"secrets": 1}),
        )
        .await
        .unwrap();
    assert!(
        app_db
            .list_veil_logs(&ctx_b, 20)
            .await
            .unwrap()
            .iter()
            .all(|l| l.id != ds_log.id)
    );
    let mut tx2 = app_db.begin_tenant_tx(&ctx_a).await.unwrap();
    let ds_mut = sqlx::query("DELETE FROM veil_audit_log WHERE id = $1")
        .bind(ds_log.id)
        .execute(&mut *tx2)
        .await;
    assert!(ds_mut.is_err(), "DELETE on veil_audit_log must fail");
    let _ = tx2.rollback().await;
}
