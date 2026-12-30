//! Tests that a leader can get the latest remote branches through Mandor.

use std::fs;
use std::path::Path;
use std::process::Command;

use super::{ask, git, setup};

fn id(dir: &Path, name: &str) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["rev-parse", name])
        .output();
    String::from_utf8(out.unwrap().stdout).unwrap()
}

#[test]
fn fetches_without_changing_local_work() {
    let (mut ui, home) = setup();
    let project = home.join("shop");
    let fetch = ["fetch", "--project", "shop"];
    assert!(ask(&mut ui, &fetch).text.contains("no remote"));

    git(&home, &["init", "-q", "--bare", "remote.git"]);
    let remote = home.join("remote.git");
    git(
        &project,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(&project, &["push", "-q", "origin", "HEAD:refs/heads/dev"]);
    git(&project, &["fetch", "-q", "origin"]);
    git(&project, &["branch", "--no-track", "dev"]);
    let old = id(&project, "HEAD");
    assert!(ask(&mut ui, &fetch).text.starts_with("Nothing new."));

    // Someone else pushes to dev.
    git(&home, &["clone", "-q", "-b", "dev", "remote.git", "other"]);
    let other = home.join("other");
    fs::write(other.join("new"), "").unwrap();
    git(&other, &["add", "."]);
    git(&other, &["commit", "-q", "-m", "new"]);
    git(&other, &["push", "-q", "origin", "dev"]);

    // Even with a setting that would update local branches.
    let mirror = [
        "config",
        "remote.origin.fetch",
        "+refs/heads/*:refs/heads/*",
    ];
    git(&project, &mirror);
    fs::write(project.join("draft"), "mine").unwrap();
    let reply = ask(&mut ui, &fetch);
    assert!(
        reply.ok && reply.text.starts_with("Changed: origin/dev."),
        "{}",
        reply.text
    );
    assert_eq!(id(&project, "origin/dev"), id(&other, "HEAD"));
    assert_eq!(id(&project, "HEAD"), old);
    assert_eq!(id(&project, "refs/heads/dev"), old);
    assert_eq!(fs::read_to_string(project.join("draft")).unwrap(), "mine");
    assert!(!project.join("new").exists());

    // Only the leader's own projects.
    assert!(!ask(&mut ui, &["fetch", "--project", "other"]).ok);
}
