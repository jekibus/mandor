//! Tests several commits and the push in one proposal, approved once.

use std::fs;
use std::path::Path;
use std::process::Command;

use super::{approve, ask, git, setup};
use crate::ui_tests::Ui;

fn log(dir: &Path, name: &str) -> String {
    let args = ["log", "--format=%s", name, "--"];
    let out = Command::new("git").current_dir(dir).args(args).output();
    String::from_utf8(out.unwrap().stdout).unwrap()
}

fn news(ui: &mut Ui) -> String {
    ask(ui, &["worker", "wait"]).text
}

#[test]
fn commits_and_push_are_approved_once() {
    let (mut ui, home) = setup();
    let project = home.join("shop");
    let remote = home.join("remote.git");
    git(&home, &["init", "-q", "--bare", "remote.git"]);
    git(&project, &["config", "user.name", "test"]);
    git(&project, &["config", "user.email", "test@example.invalid"]);
    git(
        &project,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(&project, &["push", "-q", "origin", "HEAD:dev"]);
    let new = ["worker", "new", "--project", "shop", "--name", "one"];
    let new = [
        &new[..],
        &["--base", "dev", "--issue", "none", "--task", "do this"],
    ]
    .concat();
    assert!(ask(&mut ui, &new).ok);
    approve(&mut ui);
    ui.shows("●  one job");
    news(&mut ui);

    let dir = home.join(".mandor/worktrees/shop/one");
    for name in ["a", "b", "c"] {
        fs::write(dir.join(name), format!("text-{name}\n")).unwrap();
    }
    let deliver = |ui: &mut Ui, plan: &str| ask(ui, &["worker", "deliver", "one", plan]);
    for wrong in [
        "{}",
        r#"{"commits": [{"message": "x", "files": ["missing"]}]}"#,
        r#"{"commits": [{"message": "x"}, {"message": "nothing left"}]}"#,
        r#"{"commits": [{"message": "x"}], "force": true}"#,
    ] {
        assert!(!deliver(&mut ui, wrong).ok, "{wrong}");
    }

    let plan = r#"{"commits": [{"message": "first part\n\ndetails", "files": ["a"]},
        {"message": "second part", "files": ["b"]}], "push": true}"#;
    let reply = deliver(&mut ui, plan);
    assert!(reply.ok, "{}", reply.text);
    assert!(!deliver(&mut ui, plan).ok, "still waiting");
    ui.click("INBOX]");
    ui.shows("Inbox (1): commits + push");
    ui.shows("1. first part  (1 file)");
    ui.shows("Some changes are not part of this");
    ui.click("[R REJECT]");
    assert!(news(&mut ui).contains("rejected"));
    assert_eq!(log(&dir, "HEAD"), "first\n");

    assert!(deliver(&mut ui, plan).ok);
    // Later changes are not included.
    fs::write(dir.join("a"), "later\n").unwrap();
    approve(&mut ui);
    let text = news(&mut ui);
    assert!(
        text.contains("2 commits") && text.contains("Pushed."),
        "{text}"
    );
    let want = "second part\nfirst part\nfirst\n";
    assert_eq!(log(&dir, "HEAD"), want);
    assert_eq!(log(&remote, "mandor/one"), want);
    assert_eq!(fs::read_to_string(dir.join("a")).unwrap(), "later\n");

    // The push fails: the commits stay, and the leader hears about both.
    assert!(
        deliver(
            &mut ui,
            r#"{"commits": [{"message": "third"}], "push": true}"#
        )
        .ok
    );
    fs::rename(&remote, home.join("gone")).unwrap();
    approve(&mut ui);
    let text = news(&mut ui);
    assert!(
        text.contains("1 commit") && text.contains("push failed"),
        "{text}"
    );
    assert!(log(&dir, "HEAD").starts_with("third\n"));
}
