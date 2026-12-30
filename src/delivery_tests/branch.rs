//! Tests one worker doing several branches in turns.

use std::fs;

use super::{FILES, save, setup};
use crate::cleanup::{State, remove};
use crate::delivery::*;
use crate::store::Worker;
use crate::worker::git;

fn text(result: anyhow::Result<String>) -> String {
    result.unwrap_or_else(|e| format!("{e:#}"))
}

/// Commit everything in the worker's folder, the way Mandor does.
fn finish(w: &Worker, message: &str) {
    let ready = prepare(&w.worktree, message, &FILES, None).unwrap();
    commit(w, &ready).unwrap();
}

fn on(w: &Worker, branch: &str, earlier: &[&str]) -> Worker {
    Worker {
        branch: branch.into(),
        earlier: earlier.iter().map(|b| b.to_string()).collect(),
        ..w.clone()
    }
}

#[test]
fn next_branch_starts_clean_and_loses_nothing() {
    let (first, _) = setup();
    let dir = first.worktree.clone();
    fs::write(dir.join("seven"), "7\n").unwrap();
    assert!(text(switch(&first, "feat/8")).contains("uncommitted changes"));
    finish(&first, "seven");
    assert!(text(switch(&first, "feat/8")).contains("1 unpushed commits"));
    push(&first, &head(&dir).unwrap()).unwrap();

    // Someone else's work arrives on the base branch in the meantime.
    let project = first.project.clone();
    git(&project, &["switch", "-q", "dev"]).unwrap();
    save(&project, "package.json", "{}\n");
    git(&project, &["push", "-q", "origin", "dev"]).unwrap();
    git(&project, &["switch", "-q", "other"]).unwrap();

    assert!(text(switch(&first, "dev")).contains("is the base branch"));
    assert!(text(switch(&first, "other")).contains("already exists"));
    assert!(text(switch(&first, "a..b")).contains("invalid branch name"));
    let done = switch(&first, "feat/8").unwrap();
    assert!(done.contains("new branch feat/8, made from the latest origin/dev"));
    assert!(done.contains("install again"), "{done}");
    assert!(dir.join("package.json").exists() && !dir.join("seven").exists());
    assert_eq!(fs::read_to_string(dir.join(".env")).unwrap(), "SECRET");

    let second = on(&first, "feat/8", &["feat/7"]);
    fs::write(dir.join("eight"), "8\n").unwrap();
    finish(&second, "eight");
    let (_, shown) = prepare_push(&second).unwrap();
    assert!(shown.contains("eight") && !shown.contains("seven"));
    push(&second, &head(&dir).unwrap()).unwrap();

    // Back to the first one, for example after review comments.
    let back = switch(&second, "feat/7").unwrap();
    assert!(back.contains("back on its earlier branch feat/7"));
    assert!(dir.join("seven").exists() && !dir.join("eight").exists());

    // Only the branch with unpushed work is kept.
    let last = on(&first, "feat/7", &["feat/8"]);
    fs::write(dir.join("more"), "x\n").unwrap();
    finish(&last, "more");
    let state = State::read(&last).unwrap();
    assert_eq!((state.unsent, &state.kept[..]), (1, &["feat/7".into()][..]));
    assert!(remove(&last, &state).unwrap().contains("feat/7"));
    let left = git(&project, &["branch", "--list", "feat/*"]).unwrap();
    assert_eq!(left.trim(), "feat/7");
}

#[test]
fn project_without_remote_needs_no_push() {
    let (w, _) = setup();
    let w = Worker { local: true, ..w };
    fs::write(w.worktree.join("seven"), "7\n").unwrap();
    finish(&w, "seven");
    assert!(switch(&w, "feat/8").unwrap().contains("latest dev"));
    assert!(!w.worktree.join("seven").exists());
}
