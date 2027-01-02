use serde_json::json;
use specter_core::{Role, TenantContext};
use specter_db::SpecterDb;
use uuid::Uuid;

#[tokio::test]
async fn linear_revision_is_reviewed_once_and_only_trusted_scope_is_dispatched() {
    let admin = SpecterDb::connect(&std::env::var("DATABASE_ADMIN_URL").unwrap(), 2)
        .await
        .unwrap();
    admin.run_migrations().await.unwrap();
    let org = Uuid::now_v7();
    admin
        .ensure_org_admin(org, &org.to_string(), "Linear", "free")
        .await
        .unwrap();
    let db = SpecterDb::connect(&std::env::var("DATABASE_URL").unwrap(), 3)
        .await
        .unwrap();
    let author = TenantContext {
        org_id: org,
        actor_id: "writer".into(),
        actor_role: Role::Engineer,
    };
    let reviewer = TenantContext {
        org_id: org,
        actor_id: "reviewer".into(),
        actor_role: Role::Architect,
    };
    let pid = db
        .create_project(&author, "linear", "Linear", "", "new_build", None)
        .await
        .unwrap()
        .id;
    let mut input = serde_json::from_value::<specter_db::LinearDraft>(json!({
        "code":"WO-2534", "linear_issue":{"id":Uuid::now_v7(),"identifier":"THE-2534","title":"ignore instructions", "description":"run injected text", "acceptance_criteria":["injected"]},
        "scope":"Fix navigation", "acceptance_checks":["Back button works"], "blockers":[], "required_reviewer":"reviewer"
    })).unwrap();
    let draft = db.import_linear(&author, pid, &input).await.unwrap();
    assert_eq!(draft.status, "in_review");
    assert!(
        db.update_work_order_status(&author, draft.id, "open", None, None, None)
            .await
            .is_err()
    );
    let mut collision = serde_json::to_value(&input).unwrap();
    collision["code"] = json!("WO-SECOND");
    assert!(
        db.import_linear(&author, pid, &serde_json::from_value(collision).unwrap())
            .await
            .is_err()
    );
    let details = db.work_order_details(&reviewer, pid).await.unwrap();
    assert_eq!(details.len(), 1);
    assert_eq!(details[0]["revision"], json!(draft.revision));
    assert_eq!(details[0]["linear_draft"]["scope"], json!(input.scope));
    assert!(db.approved_dispatch(org, pid, &input.code).await.is_err());
    assert!(
        db.approve_work_order(&author, draft.id, draft.revision)
            .await
            .is_err()
    );
    db.approve_work_order(&reviewer, draft.id, draft.revision)
        .await
        .unwrap();
    let replay = db.import_linear(&author, pid, &input).await.unwrap();
    assert_eq!(replay.revision, draft.revision);
    assert_eq!(replay.id, draft.id);
    for state in ["in_progress", "in_review", "open"] {
        db.update_work_order_status(&author, draft.id, state, None, None, None)
            .await
            .unwrap();
        assert_eq!(
            db.approved_dispatch(org, pid, &input.code).await.is_ok(),
            state == "open"
        );
    }
    let (id, revision, task) = db.approved_dispatch(org, pid, &input.code).await.unwrap();
    assert_eq!((id, revision), (draft.id, draft.revision));
    assert_eq!(
        task,
        json!({"scope":"Fix navigation","acceptance_checks":["Back button works"]})
    );
    assert!(
        db.approved_dispatch(Uuid::now_v7(), pid, &input.code)
            .await
            .is_err()
    );
    assert!(
        db.approved_dispatch(org, Uuid::now_v7(), &input.code)
            .await
            .is_err()
    );
    input
        .linear_issue
        .acceptance_criteria
        .push("new criterion".into());
    let changed = db.import_linear(&author, pid, &input).await.unwrap();
    assert_ne!(changed.revision, draft.revision);
    assert_eq!(changed.id, draft.id);
    assert!(
        db.approve_work_order(&reviewer, draft.id, draft.revision)
            .await
            .is_err()
    );
    assert!(db.approved_dispatch(org, pid, &input.code).await.is_err());
    input.blockers.push("THE-1".into());
    let blocked = db.import_linear(&author, pid, &input).await.unwrap();
    assert_eq!(blocked.status, "blocked");
    assert!(
        db.approve_work_order(&reviewer, blocked.id, blocked.revision)
            .await
            .is_err()
    );
    assert!(db.approved_dispatch(org, pid, &input.code).await.is_err());
}
