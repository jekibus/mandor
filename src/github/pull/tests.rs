//! Tests comparing branches in temporary repos.

use std::fs;
use std::path::PathBuf;

use super::*;
use crate::tests::temp_dir;

fn run(dir: &Path, args: &[&str]) {
    let user = ["-c", "user.name=test", "-c", "user.email=t@example.invalid"];
    git(dir, &[&user[..], args].concat()).unwrap();
}

fn commit(dir: &Path, file: &str, text: &str, message: &str) {
    fs::write(dir.join(file), text).unwrap();
    run(dir, &["add", "."]);
    run(dir, &["commit", "-q", "-m", message]);
}

/// Project "work" on branch "feat", which is not pushed, with "dev" on the remote.
fn setup() -> PathBuf {
    let home = temp_dir();
    run(&home, &["init", "-q", "--bare", "-b", "dev", "remote"]);
    run(&home, &["clone", "-q", "remote", "work"]);
    let work = home.join("work");
    run(&work, &["switch", "-q", "-C", "dev"]);
    commit(&work, "a.txt", "one\n", "first");
    run(&work, &["push", "-q", "origin", "dev"]);
    run(&work, &["switch", "-q", "-c", "feat"]);
    commit(&work, "b.txt", "b\n", "feat: login\n\nWith a form.");
    work
}

fn fails(work: &Path, from: &str, to: &str, sent: bool) -> String {
    format!("{:#}", compare(work, from, to, sent).unwrap_err())
}

#[test]
fn lists_branches_and_suggests_both() {
    let work = setup();
    let found = branches(&work, None).unwrap();
    assert_eq!(found.all, ["dev", "feat"]);
    assert_eq!(found.remote, ["dev"]);
    assert_eq!((found.from.as_str(), found.to.as_str()), ("feat", "dev"));

    run(&work, &["push", "-q", "origin", "dev:main"]);
    assert_eq!(branches(&work, Some("main")).unwrap().to, "main");

    run(&work, &["remote", "remove", "origin"]);
    let error = branches(&work, None).unwrap_err().to_string();
    assert!(error.contains("no remote"), "{error}");
}

#[test]
fn compares_and_writes_the_text() {
    let work = setup();
    let one = compare(&work, "feat", "dev", false).unwrap();
    assert_eq!((one.push, one.commits, one.files), (Some(1), 1, 1));
    assert_eq!(one.conflicts, Some(Vec::new()));
    assert_eq!(
        (one.title.as_str(), one.body.as_str()),
        ("feat: login", "With a form.")
    );

    run(&work, &["push", "-q", "origin", "feat"]);
    assert_eq!(compare(&work, "feat", "dev", true).unwrap().push, None);
    commit(&work, "b.txt", "c\n", "fix: wrong message");
    let two = compare(&work, "feat", "dev", true).unwrap();
    assert_eq!((two.push, two.commits, two.files), (Some(1), 2, 1));
    assert_eq!(two.title, "feat: login");
    assert_eq!(two.body, "- feat: login\n- fix: wrong message");
    // Deleted on GitHub: the old copy of the remote branch does not count.
    assert!(compare(&work, "feat", "dev", false).unwrap().push.is_some());

    run(&work, &["push", "-q", "origin", "dev:main"]);
    run(&work, &["push", "-q", "origin", "feat:dev"]);
    run(&work, &["branch", "-q", "-D", "dev"]);
    let shared = compare(&work, "dev", "main", true).unwrap();
    assert_eq!((shared.push, shared.commits), (None, 2));
    assert_eq!(shared.title, "Merge dev into main");
}

#[test]
fn refuses_what_cannot_become_a_pr() {
    let work = setup();
    assert!(fails(&work, "dev", "dev", true).contains("two different"));
    run(&work, &["branch", "same", "dev"]);
    assert!(fails(&work, "same", "dev", false).contains("no commits"));

    // Both sides have commits the other does not know.
    run(&work, &["push", "-q", "origin", "feat"]);
    run(&work, &["reset", "-q", "--hard", "HEAD~1"]);
    commit(&work, "c.txt", "c\n", "other");
    let error = fails(&work, "feat", "dev", true);
    assert!(error.contains("PULL it first"), "{error}");
}

#[test]
fn finds_conflicts_without_touching_files() {
    let work = setup();
    commit(&work, "a.txt", "feat\n", "change a");
    run(&work, &["switch", "-q", "dev"]);
    commit(&work, "a.txt", "dev\n", "change a too");
    run(&work, &["push", "-q", "origin", "dev"]);
    let found = compare(&work, "feat", "dev", false).unwrap();
    assert_eq!(found.conflicts, Some(vec!["a.txt".to_string()]));
    assert_eq!(git(&work, &["status", "--porcelain"]).unwrap(), "");
    assert_eq!(fs::read_to_string(work.join("a.txt")).unwrap(), "dev\n");
}

#[test]
fn leaders_only_compare_what_is_on_github() {
    let work = setup();
    let error = |from, to| format!("{:#}", compare_remote(&work, from, to).unwrap_err());
    assert!(error("feat", "dev").contains("feat is not on GitHub"));
    assert!(error("dev", "dev").contains("same branch"));
    run(&work, &["push", "-q", "origin", "feat"]);
    assert!(error("dev", "feat").contains("no commits"));
    // Not pushed, so it is not part of the PR.
    commit(&work, "c.txt", "c\n", "later");
    let found = compare_remote(&work, "feat", "dev").unwrap();
    assert_eq!((found.push, found.commits), (None, 1));
    assert_eq!(found.list, "- feat: login");
}
