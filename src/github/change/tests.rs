//! Tests changes against a small copy of GitHub.

use std::cell::RefCell;

use anyhow::{Result, bail};
use serde_json::{Value, json};

use super::{Act, Change, Planned, apply, new, parse, prepare};
use crate::github::Compare;

struct Hub {
    issue: RefCell<Value>,
    pull: RefCell<Value>,
    tags: RefCell<Vec<&'static str>>,
    sent: RefCell<Vec<(String, Value)>>,
}

impl Hub {
    fn new() -> Self {
        Self {
            issue: RefCell::new(json!({
                "number": 7, "title": "Sum", "body": "one\r\n- [x] two", "state": "open",
                "html_url": "https://example.invalid/7", "user": { "login": "Me" },
                "labels": [{ "name": "bug" }, { "name": "old" }], "assignees": [{ "login": "ana" }],
            })),
            pull: RefCell::new(json!({ "head": { "sha": "abc" }, "draft": false, "node_id": "N" })),
            tags: RefCell::default(),
            sent: RefCell::default(),
        }
    }

    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        if method != "GET" {
            let body = body.unwrap_or_default();
            self.sent
                .borrow_mut()
                .push((format!("{method} {path}"), body.clone()));
            let mut made = self.issue.borrow().clone();
            if let Some(people) = body["assignees"].as_array() {
                made["assignees"] = people.iter().map(|p| json!({ "login": p })).collect();
            }
            return Ok(made);
        }
        Ok(match path.trim_start_matches("repos/me/shop/") {
            "repos/{owner}/{repo}" => json!({ "full_name": "me/shop" }),
            "git/ref/heads/dev" => json!({ "object": { "sha": "abc" } }),
            "user" => json!({ "login": "me" }),
            "issues/7" => self.issue.borrow().clone(),
            "pulls/7" => self.pull.borrow().clone(),
            "labels?per_page=100" => json!([{ "name": "Fix" }, { "name": "bug" }]),
            "assignees/me" | "assignees/bo" => Value::Null,
            "actions/runs?per_page=100&head_sha=abc" => json!({ "workflow_runs": [
                { "id": 2, "conclusion": "failure" }, { "id": 1, "conclusion": "success" },
            ] }),
            "commits/main" => {
                json!({ "sha": "abcdef0123", "commit": { "message": "Fix\n\nmore" } })
            }
            path if path.starts_with("git/matching-refs/tags/") => {
                let tag = |t: &&str| json!({ "ref": format!("refs/tags/{t}") });
                self.tags.borrow().iter().map(tag).collect()
            }
            _ => bail!("404 {path}"),
        })
    }

    fn plan(&self, line: &str) -> Result<Planned> {
        prepare::plan(&|m, p, b| self.call(m, p, b), &change(line)?)
    }

    fn apply(&self, planned: &Planned) -> Result<String> {
        apply::apply(&|m, p, b| self.call(m, p, b), planned)
    }

    fn make_pr(&self) {
        self.issue.borrow_mut()["pull_request"] = json!({});
    }

    fn last(&self) -> (String, Value) {
        self.sent.borrow().last().cloned().unwrap()
    }
}

/// `_` stands for a space.
fn change(line: &str) -> Result<Change> {
    let words: Vec<_> = line.split(' ').map(|w| w.replace('_', " ")).collect();
    let words: Vec<_> = words.iter().map(String::as_str).collect();
    parse(&words).map(|(_, change)| change)
}

fn error<T: std::fmt::Debug>(result: Result<T>) -> String {
    format!("{:#}", result.unwrap_err())
}

#[test]
fn edits_keep_what_others_did() {
    let hub = Hub::new();
    let line =
        "issue edit #7 --project shop --label fix --unlabel old --assign me --body one\n-_[_]_two";
    let planned = hub.plan(&line.replace("\\n", "\n")).unwrap();
    assert!(
        planned.text.ends_with("  one\n- - [x] two\n+ - [ ] two\n"),
        "{}",
        planned.text
    );
    assert!(
        planned
            .note
            .ends_with("Labels   add Fix, remove old\nAssigned add me")
    );
    assert!(hub.sent.borrow().is_empty(), "nothing is changed yet");
    // Somebody else adds a label in the meantime.
    hub.issue.borrow_mut()["labels"] = json!([{ "name": "old" }, { "name": "new" }]);
    hub.apply(&planned).unwrap();
    let (path, body) = hub.last();
    assert_eq!(path, "PATCH repos/me/shop/issues/7");
    assert_eq!(body["labels"], json!(["new", "Fix"]));
    assert_eq!(body["assignees"], json!(["ana", "me"]));
    assert!(body["title"].is_null());

    let count = hub.sent.borrow().len();
    hub.issue.borrow_mut()["body"] = json!("one\n- [x] two\nmore");
    assert!(error(hub.apply(&planned)).contains("the text of #7 changed"));
    assert_eq!(hub.sent.borrow().len(), count);
}

#[test]
fn refuses_what_github_would_ignore() {
    let hub = Hub::new();
    for (line, why) in [
        (
            "issue edit 7 --project shop --label x",
            "Available: Fix | bug",
        ),
        (
            "issue edit 7 --project shop --assign eve",
            "eve has no access",
        ),
        (
            "issue edit 7 --project shop --unlabel fix",
            "does not have fix",
        ),
        (
            "issue edit 7 --project shop --title Sum",
            "already what it says",
        ),
        ("issue reopen 7 --project shop", "already open"),
        (
            "pr comment 7 --project shop --body x",
            "an issue, use issue",
        ),
    ] {
        let error = error(hub.plan(line));
        assert!(error.contains(why), "{line}: {error}");
    }
}

#[test]
fn pr_changes_belong_to_the_code_that_was_seen() {
    let hub = Hub::new();
    hub.make_pr();
    let review = "pr review 7 --project shop --body x --verdict";
    assert!(error(hub.plan(&format!("{review} approve"))).contains("own PR"));
    let comment = hub.plan(&format!("{review} comment")).unwrap();
    let rerun = hub.plan("pr rerun 7 --project shop").unwrap();
    hub.apply(&comment).unwrap();
    assert_eq!(hub.last().1["commit_id"], "abc");
    hub.apply(&rerun).unwrap();
    let path = "POST repos/me/shop/actions/runs/2/rerun-failed-jobs";
    assert_eq!(hub.last().0, path);

    hub.pull.borrow_mut()["head"]["sha"] = json!("def");
    assert!(error(hub.apply(&comment)).contains("the code of #7 changed"));
    hub.pull.borrow_mut()["merged"] = json!(true);
    assert!(error(hub.plan("pr close 7 --project shop")).contains("already merged"));
}

#[test]
fn releases_use_the_commit_that_was_shown() {
    let hub = Hub::new();
    hub.tags.borrow_mut().push("v1.0");
    let planned = hub
        .plan("release new v1 --project shop --target main --body x")
        .unwrap();
    assert!(planned.note.contains("main: abcdef01 Fix\n") && planned.note.contains("!!"));
    hub.apply(&planned).unwrap();
    assert_eq!(hub.last().1["target_commitish"], "abcdef0123");
    hub.tags.borrow_mut().push("v1");
    assert!(error(hub.apply(&planned)).contains("exists by now"));
}

#[test]
fn a_new_pr_holds_what_was_shown() {
    let hub = Hub::new();
    let line = "pr new --project shop --from dev --to main --title Dev_to_main --draft --body x";
    let change = change(line).unwrap();
    assert!(change.alone());
    let Act::New(pr) = &change.act else {
        panic!("{change:?}");
    };
    let mut found = Compare {
        head: "abc".into(),
        push: None,
        commits: 2,
        files: 3,
        conflicts: Some(vec!["a.txt".into()]),
        title: String::new(),
        body: String::new(),
        list: "- one\n- two".into(),
    };
    let planned = new::describe("me/shop".into(), &change, pr, &found);
    assert!(planned.note.contains("2 commits, 3 files") && planned.note.contains("!! CONFLICTS"));
    assert!(planned.text.contains("Dev to main") && planned.text.ends_with("- one\n- two"));
    hub.apply(&planned).unwrap();
    let (path, body) = hub.last();
    assert_eq!(path, "POST repos/me/shop/pulls");
    assert_eq!(
        (&body["head"], &body["base"]),
        (&json!("dev"), &json!("main"))
    );
    assert_eq!(body["draft"], true);

    found.head = "old".into();
    let planned = new::describe("me/shop".into(), &change, pr, &found);
    assert!(error(hub.apply(&planned)).contains("other commits"));
    assert_eq!(hub.sent.borrow().len(), 1);
}

#[test]
fn refuses_wrong_commands() {
    for wrong in [
        "issue edit 7 --project shop",
        "issue edit 7 --body x",
        "issue edit x --project shop --title a",
        "issue edit 7 --project shop --title a --title b",
        "issue edit 7 --project shop --assign ../a",
        "issue edit 7 --project shop --reviewer bo",
        "issue comment 7 --project shop",
        "issue comment 7 --project shop --body _",
        "issue close 7 --project shop --reason bored",
        "issue draft 7 --project shop",
        "pr close 7 --project shop --reason completed",
        "pr review 7 --project shop --verdict yes --body x",
        "release new ../v1 --project shop --target main --body x",
        "release new v1 --project shop --target ../../x --body x",
        "release new v1 --project shop --body x",
        "pr new --project shop --from dev --title a --body x",
        "pr new --project shop --from ../dev --to main --title a --body x",
        "pr new --project shop --from dev --to main --title a\nb --body x",
        "pr new --project shop --from dev --to main --body x",
        "issue new --project shop --from dev --to main --title a --body x",
    ] {
        assert!(change(wrong).is_err(), "{wrong}");
    }
}
