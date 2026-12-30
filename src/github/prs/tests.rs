//! Tests PR summaries and merge requirements.

use serde_json::json;

use super::*;

fn pr(change: serde_json::Value) -> serde_json::Value {
    let mut pr = json!({
        "number": 5, "title": "Import", "isDraft": false, "isCrossRepository": false, "mergeable": "MERGEABLE",
        "statusCheckRollup": [
            { "name": "test", "status": "COMPLETED", "conclusion": "FAILURE", "startedAt": "2026-01-01" },
            { "name": "test", "status": "COMPLETED", "conclusion": "SUCCESS", "startedAt": "2026-01-02" },
            { "context": "outside", "state": "SUCCESS" },
        ],
        "latestReviews": [], "state": "OPEN", "mergeStateStatus": "CLEAN",
        "baseRefName": "dev", "headRefName": "feat/5", "headRefOid": "abc",
        "author": { "login": "my-login" }, "commits": [{}, {}],
    });
    let change = change.as_object().unwrap().clone();
    pr.as_object_mut().unwrap().extend(change);
    pr
}

#[test]
fn summarizes_open_prs() {
    let show = |change| {
        let items = parse(&json!([pr(change)]).to_string()).unwrap();
        items[0].status.clone().unwrap()
    };
    let good = ("CI passed · no review yet".to_string(), Tone::Good);
    assert_eq!(show(json!({})), good);
    let branch = |change| {
        let items = parse(&json!([pr(change)]).to_string()).unwrap();
        items[0].branch.clone()
    };
    assert_eq!(branch(json!({})).as_deref(), Some("feat/5"));
    assert_eq!(branch(json!({ "isCrossRepository": true })), None);
    let bad = json!({ "mergeable": "CONFLICTING", "statusCheckRollup": [] });
    assert_eq!(show(bad).0, "conflict · no CI · no review yet");
    let wait =
        json!({ "statusCheckRollup": [{ "name": "a", "status": "QUEUED", "conclusion": "" }] });
    assert_eq!(show(wait).1, Tone::Wait);
}

#[test]
fn merges_only_healthy_prs() {
    let judge = |change| judge(serde_json::from_value(pr(change)).unwrap());
    let ok = judge(json!({})).unwrap();
    assert_eq!((ok.base.as_str(), ok.head.as_str()), ("dev", "abc"));
    assert_eq!(ok.text[1], "feat/5 · 2 commits · by my-login");
    for bad in [
        json!({ "state": "MERGED" }),
        json!({ "isDraft": true }),
        json!({ "mergeable": "CONFLICTING" }),
        json!({ "mergeStateStatus": "BLOCKED" }),
        json!({ "statusCheckRollup": [{ "name": "a", "status": "IN_PROGRESS" }] }),
        json!({ "statusCheckRollup": [{ "name": "a", "conclusion": "CANCELLED" }] }),
    ] {
        assert!(judge(bad.clone()).is_err(), "{bad}");
    }
}
