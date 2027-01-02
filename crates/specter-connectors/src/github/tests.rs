use super::*;
use serde_json::json;

const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
fn target() -> Target {
    Target {
        repository: "org/repo".into(),
        repository_id: 11,
        branch: "main".into(),
        number: 7,
        head: SHA.into(),
        required: [("build".into(), 42)].into(),
        trigger: Trigger::Review(9),
    }
}
fn review() -> Value {
    json!({"data":{"repository":{"databaseId":11,"nameWithOwner":"org/repo","pullRequest":{
        "number":7,"baseRefName":"main","headRefOid":SHA,"state":"OPEN","isDraft":false,
        "reviewDecision":"APPROVED","latestReviews":{"pageInfo":{"hasNextPage":false},
        "nodes":[{"databaseId":9,"state":"APPROVED","commit":{"oid":SHA},"authorCanPushToRepository":true}]}
    }}}})
}
fn checks() -> Value {
    json!({"total_count":1,"check_runs":[{"id":1,"name":"build","head_sha":SHA,"app":{"id":42},"status":"completed","conclusion":"success"}]})
}
#[test]
fn exact_head_and_trusted_sources_only() {
    let mut t = target();
    assert!(verify(&t, &checks(), &review()).is_ok());
    for (key, val) in [
        ("/head_sha", json!("old")),
        ("/app/id", json!(77)),
        ("/conclusion", json!("failure")),
        ("/status", json!("queued")),
        ("/name", json!("other")),
    ] {
        let mut c = checks();
        *c["check_runs"][0].pointer_mut(key).unwrap() = val;
        assert!(verify(&t, &c, &review()).is_err(), "{key}");
    }
    for (key, val) in [
        ("/headRefOid", json!("old")),
        ("/reviewDecision", json!("CHANGES_REQUESTED")),
        ("/latestReviews/nodes/0/commit/oid", json!("old")),
        (
            "/latestReviews/nodes/0/authorCanPushToRepository",
            json!(false),
        ),
        ("/latestReviews/pageInfo/hasNextPage", json!(true)),
        ("/baseRefName", json!("other")),
    ] {
        let mut r = review();
        *r["data"]["repository"]["pullRequest"]
            .pointer_mut(key)
            .unwrap() = val;
        assert!(verify(&t, &checks(), &r).is_err(), "{key}");
    }
    let mut r = review();
    r["errors"] = json!([{"type":"FORBIDDEN"}]);
    assert!(verify(&t, &checks(), &r).is_err());
    t.trigger = Trigger::Check(2);
    assert!(verify(&t, &checks(), &review()).is_err());
    t.trigger = Trigger::Check(1);
    assert!(verify(&t, &checks(), &review()).is_ok());
    t.required.clear();
    assert!(verify(&t, &checks(), &review()).is_err());
}
