//! Tests commit and push with a real repo and remote in a temporary folder.

mod branch;

use std::fs;
use std::path::Path;

use crate::delivery::*;
use crate::store::{Pr, Worker};
use crate::tests::temp_dir;
use crate::worker::{create_worktree, git, repo};

const FILES: [String; 0] = [];

/// A remote with a `dev` branch, its clone, and a worker's worktree.
fn setup() -> (Worker, std::path::PathBuf) {
    let dir = temp_dir().canonicalize().unwrap();
    let project = dir.join("shop");
    git(&dir, &["init", "-q", "--bare", "-b", "dev", "remote.git"]).unwrap();
    git(&dir, &["clone", "-q", "remote.git", "shop"]).unwrap();
    git(&project, &["config", "user.name", "test"]).unwrap();
    git(&project, &["config", "user.email", "test@example.invalid"]).unwrap();
    git(&project, &["switch", "-qc", "dev"]).unwrap();
    save(&project, "a", "first\n");
    git(&project, &["push", "-q", "origin", "dev"]).unwrap();
    fs::write(project.join(".env"), "SECRET").unwrap();
    // The main folder is on another branch: the worker still starts from dev.
    git(&project, &["switch", "-qc", "other"]).unwrap();
    save(&project, "b", "not dev\n");
    let worker = Worker {
        project: project.clone(),
        branch: "feat/7".into(),
        base: Some("dev".into()),
        worktree: dir.join("w"),
        ..Worker::default()
    };
    create_worktree(&repo(&project).unwrap(), &worker).unwrap();
    (worker, dir.join("remote.git"))
}

fn save(dir: &Path, name: &str, text: &str) {
    fs::write(dir.join(name), text).unwrap();
    git(dir, &["add", name]).unwrap();
    git(dir, &["commit", "-qm", name]).unwrap();
}

#[test]
fn commits_exactly_what_was_shown() {
    let (w, _) = setup();
    let dir = &w.worktree;
    assert!(!dir.join("b").exists());
    fs::write(dir.join("a"), "seen\n").unwrap();
    fs::write(dir.join("c"), "feature two\n").unwrap();
    let one = prepare(dir, "feature one", &["a".into()], None).unwrap();
    let two = prepare(dir, "feature two", &FILES, Some(&one.id)).unwrap();
    assert!(show(dir, &one).unwrap().contains("+seen"));
    let text = show(dir, &two).unwrap();
    assert!(text.contains("+feature two") && !text.contains("seen"));
    assert!(!text.contains("SECRET"), "{text}");
    // Not approved yet: the branch has not changed.
    assert_eq!(head(dir).unwrap(), one.parent);

    fs::write(dir.join("a"), "sneaky\n").unwrap();
    assert!(commit(&w, &two).is_err(), "wrong order");
    commit(&w, &one).unwrap();
    commit(&w, &two).unwrap();
    assert_eq!(git(dir, &["show", "HEAD:a"]).unwrap(), "seen\n");
    assert_eq!(
        git(dir, &["log", "--format=%s", "-2"]).unwrap(),
        "feature two\nfeature one\n"
    );
    // Later changes are still there, uncommitted.
    assert_eq!(fs::read_to_string(dir.join("a")).unwrap(), "sneaky\n");
    assert!(git(dir, &["status", "--short"]).unwrap().contains(" M a"));
    assert!(prepare(dir, "x", &[".env".into()], None).is_err());
}

#[test]
fn push_waits_until_base_is_merged() {
    let (w, remote) = setup();
    let dir = &w.worktree;
    assert!(prepare_push(&w).is_err(), "no commit yet");
    fs::write(dir.join("a"), "worker\n").unwrap();
    commit(&w, &prepare(dir, "feature", &FILES, None).unwrap()).unwrap();

    git(&w.project, &["switch", "-q", "dev"]).unwrap();
    save(&w.project, "a", "someone else\n");
    git(&w.project, &["push", "-q", "origin", "dev"]).unwrap();
    let error = prepare_push(&w).unwrap_err().to_string();
    assert!(error.contains("1 commits behind"), "{error}");

    assert!(prepare_sync(&w).unwrap().contains("Merge 1 commits"));
    let text = sync(&w).unwrap();
    assert!(text.contains("CONFLICTS") && text.contains('a'), "{text}");
    fs::write(dir.join("a"), "joined\n").unwrap();
    let merge = prepare(dir, "join dev", &FILES, None).unwrap();
    assert!(merge.merge);
    commit(&w, &merge).unwrap();
    let (id, text) = prepare_push(&w).unwrap();
    assert!(
        text.contains("feature") && !text.contains("uncommitted"),
        "{text}"
    );
    assert!(prepare_sync(&w).is_err(), "already up to date");
    push(&w, &id).unwrap();
    assert!(prepare_push(&w).is_err(), "already sent");
    let sent = git(&remote, &["rev-parse", "refs/heads/feat/7"]).unwrap();
    assert_eq!(sent.trim(), id);
    assert_eq!(git(&remote, &["show", "dev:a"]).unwrap(), "someone else\n");
}

/// A worker continues the branch of someone else's PR, while that branch is also open in the
/// main folder and gets a new commit.
#[test]
fn continues_existing_pr_branch() {
    let (first, remote) = setup();
    let project = &first.project;
    git(project, &["switch", "-qc", "feat/9", "origin/dev"]).unwrap();
    save(project, "pr", "first\n");
    git(project, &["push", "-q", "origin", "feat/9"]).unwrap();
    let w = Worker {
        branch: "mandor/pr-9-resume".into(),
        pr: Some(Pr {
            number: 9,
            branch: "feat/9".into(),
        }),
        worktree: first.worktree.with_file_name("w9"),
        ..first.clone()
    };
    create_worktree(&repo(project).unwrap(), &w).unwrap();
    let dir = &w.worktree;
    assert_eq!(fs::read_to_string(dir.join("pr")).unwrap(), "first\n");
    assert!(prepare_push(&w).is_err(), "no new commit yet");

    fs::write(dir.join("new"), "repair\n").unwrap();
    commit(&w, &prepare(dir, "repair", &FILES, None).unwrap()).unwrap();
    // The PR owner adds a commit, and dev changes too.
    save(project, "owner", "text\n");
    git(project, &["push", "-q", "origin", "feat/9"]).unwrap();
    git(project, &["switch", "-q", "dev"]).unwrap();
    save(project, "d", "dev\n");
    git(project, &["push", "-q", "origin", "dev"]).unwrap();
    let error = prepare_push(&w).unwrap_err().to_string();
    assert!(error.contains("behind origin/feat/9"), "{error}");
    // Even a direct push cannot overwrite the owner's commit.
    assert!(push(&w, &head(dir).unwrap()).is_err());

    let text = prepare_sync(&w).unwrap();
    assert!(text.contains("origin/feat/9") && text.contains("origin/dev"));
    sync(&w).unwrap();
    let (id, text) = prepare_push(&w).unwrap();
    assert!(text.contains("Push to origin/feat/9 (PR #9)"), "{text}");
    assert!(
        text.contains(" repair") && !text.contains(" owner\n"),
        "{text}"
    );
    push(&w, &id).unwrap();
    let sent = git(&remote, &["rev-parse", "refs/heads/feat/9"]).unwrap();
    assert_eq!(sent.trim(), id);
    let names = git(&remote, &["branch", "--list", "mandor/*"]).unwrap();
    assert_eq!(names, "", "the local name is not sent");
}
