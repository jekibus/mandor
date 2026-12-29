//! Tests a worker that continues a PR, from the proposal to the push.

use std::fs;
use std::path::Path;

use anyhow::{Result, bail};

use super::{approve, ask, git, setup, wait};
use crate::github::Head;
use crate::store::Store;

/// PR 9 belongs to someone else. Treated as closed if there is a file `closed`.
fn head(project: &Path, number: u64) -> Result<Head> {
    if number != 9 || project.join("closed").exists() {
        bail!("PR #{number} is no longer open");
    }
    Ok(Head {
        number,
        title: "Fix import".into(),
        branch: "feat/9".into(),
        base: "dev".into(),
        author: "mate".into(),
        mine: false,
    })
}

#[test]
fn worker_continues_pr_after_approval() {
    let (mut ui, home) = setup();
    ui.app.github.source.head = head;
    let project = home.join("shop");
    git(&home, &["init", "-q", "--bare", "remote.git"]);
    git(&project, &["config", "user.name", "test"]);
    git(&project, &["config", "user.email", "test@example.invalid"]);
    let origin = home.join("remote.git");
    git(
        &project,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    git(&project, &["push", "-q", "origin", "HEAD:dev"]);
    git(&project, &["push", "-q", "origin", "HEAD:feat/9"]);

    let new = |name: &'static str, pr: &'static str| {
        let args = ["worker", "new", "--project", "shop", "--name", name];
        [&args[..], &["--pr", pr, "--task", "do this"]].concat()
    };
    assert!(!ask(&mut ui, &new("wrong", "8")).ok);
    assert!(ask(&mut ui, &new("resume", "9")).ok);
    let again = ask(&mut ui, &new("second", "9"));
    assert!(again.text.contains("already has branch"), "{}", again.text);

    ui.click("INBOX]");
    ui.shows("feat/9 (PR #9) from dev");
    ui.shows("!! This PR belongs to mate.");
    ui.shows("do this");
    ui.click("[ESC LATER]");
    approve(&mut ui);
    ui.shows("●  resume job");
    let worktree = home.join(".mandor/worktrees/shop/resume");
    assert!(worktree.join(".git").is_file());
    let store = Store::load(&home, &home.join(".mandor")).unwrap();
    assert_eq!(store.last_base(&project), None, "not the user's choice");

    fs::write(worktree.join("new"), "text").unwrap();
    assert!(ask(&mut ui, &["worker", "commit", "resume", "--message", "new"]).ok);
    approve(&mut ui);
    let pr = ["worker", "pr", "resume", "--title", "a", "--body", "b"];
    assert!(ask(&mut ui, &pr).text.contains("already has a PR"));
    // The PR is closed while the worker is working.
    fs::write(project.join("closed"), "").unwrap();
    assert!(!ask(&mut ui, &["worker", "push", "resume"]).ok);
    fs::remove_file(project.join("closed")).unwrap();
    let push = ask(&mut ui, &["worker", "push", "resume"]);
    assert!(push.ok, "{}", push.text);
    approve(&mut ui);
    let sent = home.join("remote.git/refs/heads/feat/9");
    let old = home.join("remote.git/refs/heads/dev");
    let read = |path: &Path| fs::read_to_string(path).unwrap();
    wait("push", || {
        ui.screen();
        read(&sent) != read(&old)
    });
}
