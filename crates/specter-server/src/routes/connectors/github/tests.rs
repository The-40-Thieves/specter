use super::*;
const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
fn binding() -> Binding {
    Binding {
        org_id: Uuid::new_v4(),
        project_id: Uuid::new_v4(),
        repository: "org/repo".into(),
        repository_id: 4,
        required_checks: [("test".into(), 88)].into(),
    }
}
fn body(now: DateTime<Utc>) -> Value {
    json!({"repository":{"full_name":"org/repo","id":4},"action":"submitted","review":{"id":9,"commit_id":SHA,"submitted_at":now,"state":"approved"},"pull_request":{"number":8,"head":{"sha":SHA},"base":{"ref":"main"}}})
}
#[test]
fn reject_ambiguous_webhook_payloads() {
    assert!(decode_event(br#"{"action":"submitted","repository":{"id":4,"full_name":"org/repo"},"review":{"id":1,"id":2}}"#).is_err());
    assert!(decode_event(br#"{"action":"opened","action":"submitted","repository":{}}"#).is_err());
    assert!(decode_event(br#"{"repository":[],"action":"opened"}"#).is_err());
    let fixture = serde_json::to_vec(&body(Utc::now())).unwrap();
    assert!(decode_event(&fixture).is_ok());
}

#[test]
fn signed_identity_head_and_time_are_mandatory() {
    let b = binding();
    let now = Utc::now();
    let mut payload = body(now);
    let parse = |v: &Value| event(&b, "pull_request_review", v, now);
    assert!(parse(&payload).is_ok());
    assert!(parse(&body(now - chrono::Duration::minutes(11))).is_err());
    assert!(parse(&body(now + chrono::Duration::minutes(1))).is_err());
    payload["repository"]["id"] = json!(8);
    assert!(parse(&payload).is_err());
    payload = body(now);
    payload["review"]["commit_id"] = json!("old");
    assert!(parse(&payload).is_err());
}
#[test]
fn only_unambiguous_bound_triggers_can_reserve() {
    let now = Utc::now();
    let b = binding();
    let mut sync = json!({"repository":{"full_name":"org/repo","id":4},"action":"synchronize","number":8,"after":SHA,
        "pull_request":{"number":8,"head":{"sha":SHA},"base":{"ref":"main"},"updated_at":now}});
    assert!(event(&b, "pull_request", &sync, now).is_ok());
    sync["after"] = json!("old");
    assert!(event(&b, "pull_request", &sync, now).is_err());
    let mut check = json!({"repository":{"full_name":"org/repo","id":4},"action":"completed",
        "check_run":{"name":"test","app":{"id":88},"id":9,"head_sha":SHA,"completed_at":now,
        "pull_requests":[{"number":8,"head":{"sha":SHA},"base":{"ref":"main","repo":{"id":4}}}]}});
    assert!(event(&b, "check_run", &check, now).is_ok());
    check["check_run"]["app"]["id"] = json!(1);
    assert!(event(&b, "check_run", &check, now).is_err());
}

#[test]
fn durable_replay_and_order_fence() {
    let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    std::fs::create_dir(&dir).unwrap();
    let b = binding();
    let now = Utc::now();
    let (target, at) = event(&b, "pull_request_review", &body(now), now).unwrap();
    let mut receipt = Receipt::new(&b, target, at, Uuid::new_v4(), b"first");
    journal(&dir, &receipt, None).unwrap();
    assert!(journal(&dir, &receipt, None).is_err());
    let old = receipt.clone();
    receipt.at += chrono::Duration::seconds(1);
    receipt.digest = "different".into();
    assert!(journal(&dir, &receipt, None).is_err());
    receipt.delivery = Uuid::new_v4();
    receipt.digest = old.digest.clone();
    assert!(journal(&dir, &receipt, None).is_err());
    receipt.digest = "different".into();
    receipt.at = at - chrono::Duration::seconds(1);
    assert!(journal(&dir, &receipt, None).is_err());
    receipt.at = at + chrono::Duration::seconds(1);
    journal(&dir, &receipt, None).unwrap();
    assert!(journal(&dir, &old, Some(json!({}))).is_err());
    journal(&dir, &receipt, Some(json!({"review_decision":"APPROVED"}))).unwrap();
    assert!(journal(&dir, &receipt, Some(json!({}))).is_err());
    let file = dir.read_dir().unwrap().next().unwrap().unwrap().path();
    let data = std::fs::read_to_string(file).unwrap();
    assert!(data.contains("APPROVED") && data.contains(SHA));
    std::fs::remove_dir_all(dir).unwrap();
}
