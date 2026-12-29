//! Tests git commands in temporary repos.

use std::fs;
use std::path::{Path, PathBuf};

use super::*;
use crate::tests::temp_dir;

/// Repo "work" with the remote "remote", and "friend" as another person.
fn setup() -> (Runner, Runner, PathBuf) {
    let home = temp_dir().canonicalize().unwrap();
    let at = |name: &str| Runner::new(home.join(name), home.join("trash"), None);
    let top = at(".");
    top.git(&["init", "-q", "--bare", "-b", "dev", "remote"])
        .unwrap();
    for name in ["work", "friend"] {
        top.git(&["clone", "-q", "remote", name]).unwrap();
        let git = at(name);
        for (key, value) in [
            ("user.name", "test"),
            ("user.email", "test@example.invalid"),
            ("commit.gpgsign", "false"),
        ] {
            git.git(&["config", key, value]).unwrap();
        }
    }
    let (git, other) = (at("work"), at("friend"));
    commit(&git, "a.txt", "one\n");
    text(git.run(&Op::Push(Ref::local("dev"))));
    text(other.run(&Op::Fetch));
    other.git(&["switch", "-q", "dev"]).unwrap();
    (git, other, home)
}

fn write(git: &Runner, path: &str, text: &str) {
    fs::write(git.dir.join(path), text).unwrap();
}

fn commit(git: &Runner, path: &str, body: &str) {
    write(git, path, body);
    text(git.run(&Op::Commit(vec![path.into()], format!("change {path}"))));
}

#[track_caller]
fn text(done: anyhow::Result<Done>) -> String {
    match done.unwrap() {
        Done::Text(text) => text,
        Done::Conflict(files) => panic!("conflict: {files:?}"),
        Done::Next(op) => panic!("must be asked: {op:?}"),
    }
}

fn fails(done: anyhow::Result<Done>) -> String {
    format!("{:#}", done.err().expect("must fail"))
}

fn read(dir: &Path, path: &str) -> String {
    fs::read_to_string(dir.join(path)).unwrap()
}

fn remote(name: &str) -> Ref {
    Ref {
        kind: Kind::Remote,
        ..Ref::local(name)
    }
}

#[test]
fn commits_only_checked_files() {
    let (git, ..) = setup();
    write(&git, "a.txt", "two\n");
    write(&git, "*.txt", "star\n");
    write(&git, "other", "x\n");
    git.git(&["add", "other"]).unwrap();
    let paths = vec!["*.txt".to_string()];
    assert!(fails(git.run(&Op::Commit(paths.clone(), " ".into()))).contains("empty"));
    assert!(fails(git.run(&Op::Commit(vec![], "x".into()))).contains("no files"));
    let done = text(git.run(&Op::Commit(paths, "title\n\ntext".into())));
    assert!(done.ends_with(" title"), "{done}");
    let files = git.git(&["show", "--format=%b", "--name-only"]).unwrap();
    assert_eq!(
        files.split_whitespace().collect::<Vec<_>>(),
        ["text", "*.txt"]
    );
    // The others keep waiting, including those already staged.
    assert_eq!(git.dirty().unwrap(), 2);

    // Discard: old files are restored, new ones move to the trash even if staged.
    write(&git, "sub", "new\n");
    let paths = ["a.txt", "other", "sub"].map(String::from).to_vec();
    assert_eq!(text(git.run(&Op::Discard(paths))), "Discarded 3 files.");
    assert_eq!(
        (git.dirty().unwrap(), read(&git.dir, "a.txt")),
        (0, "one\n".into())
    );
    let kept = fs::read_dir(&git.trash).unwrap().next().unwrap().unwrap();
    assert_eq!(read(&kept.path(), "other"), "x\n");
    assert!(!git.dir.join("other").exists());

    fs::remove_file(git.dir.join("a.txt")).unwrap();
    text(git.run(&Op::Commit(vec!["a.txt".into()], "remove".into())));
    assert_eq!(git.dirty().unwrap(), 0);
}

#[test]
fn pull_moves_forward_or_asks() {
    let (git, other, _) = setup();
    assert_eq!(text(git.run(&Op::Pull)), "Already up to date.");
    commit(&other, "b.txt", "b\n");
    text(other.run(&Op::Push(Ref::local("dev"))));
    assert_eq!(text(git.run(&Op::Pull)), "Pulled 1 commits.");
    commit(&other, "c.txt", "c\n");
    text(other.run(&Op::Push(Ref::local("dev"))));
    commit(&git, "d.txt", "d\n");
    // Behind: the push is rejected, never forced.
    assert!(fails(git.run(&Op::Push(Ref::local("dev")))).contains("rejected"));
    let Done::Next(op) = git.run(&Op::Pull).unwrap() else {
        panic!("must ask");
    };
    assert_eq!(op, Op::Merge(remote("origin/dev")));
    let asked = plan(&git, &op).unwrap().unwrap();
    assert_eq!(asked.title, " Merge into dev? ");
    assert!(
        asked.text.contains("1 commit from origin/dev."),
        "{}",
        asked.text
    );
    text(git.run(&op));
    text(git.run(&Op::Push(Ref::local("dev"))));
    assert_eq!(read(&git.dir, "c.txt"), "c\n");
    git.git(&["switch", "-q", "-c", "new"]).unwrap();
    assert!(fails(git.run(&Op::Pull)).contains("PUSH it first"));
}

#[test]
fn conflicts_can_be_finished_or_aborted() {
    let (git, ..) = setup();
    let head = git.git(&["rev-parse", "--short", "HEAD"]).unwrap();
    let at = head.trim().to_string();
    text(git.run(&Op::Branch("feature".into(), at.clone())));
    assert_eq!(git.branch().unwrap(), "dev");
    commit(&git, "a.txt", "from dev\n");
    text(git.run(&Op::Switch(Ref::local("feature"))));
    commit(&git, "a.txt", "from feature\n");
    let merge = Op::Merge(Ref::local("dev"));
    let conflict = |git: &Runner| match git.run(&merge).unwrap() {
        Done::Conflict(files) => files,
        _ => panic!("must be a conflict"),
    };
    assert_eq!(conflict(&git), ["a.txt"]);
    assert_eq!(git.doing(), Some(Doing::Merge));
    text(git.run(&Op::Abort(Doing::Merge)));
    assert_eq!(
        (git.doing(), read(&git.dir, "a.txt")),
        (None, "from feature\n".into())
    );

    conflict(&git);
    let finish = Op::Commit(vec![], String::new());
    assert!(fails(git.run(&finish)).contains("conflict marks"));
    write(&git, "a.txt", "both\n");
    assert!(text(git.run(&finish)).contains("Merge branch 'dev'"));
    assert_eq!((git.doing(), git.dirty().unwrap()), (None, 0));

    // Merge commits can be reverted too.
    let id = git.git(&["rev-parse", "--short", "HEAD"]).unwrap();
    let revert = Op::Revert(id.trim().into());
    assert!(plan(&git, &revert).unwrap().unwrap().text.contains("merge"));
    text(git.run(&revert));
    assert_eq!(read(&git.dir, "a.txt"), "from feature\n");
}

#[test]
fn reset_keeps_uncommitted_work() {
    let (git, ..) = setup();
    let first = git.git(&["rev-parse", "--short", "HEAD"]).unwrap();
    let first = first.trim().to_string();
    commit(&git, "a.txt", "two\n");
    text(git.run(&Op::Soft(first.clone())));
    assert_eq!(
        (read(&git.dir, "a.txt").as_str(), git.dirty().unwrap()),
        ("two\n", 1)
    );
    commit(&git, "a.txt", "two\n");
    text(git.run(&Op::Push(Ref::local("dev"))));
    write(&git, "notes", "important\n");
    let hard = Op::Hard(first.clone());
    let asked = plan(&git, &hard).unwrap().unwrap().text;
    assert!(
        asked.contains("Already pushed: 1") && asked.contains("stash: 1"),
        "{asked}"
    );

    // The stash fails: nothing is reset.
    let lock = git.dir.join(".git/index.lock");
    fs::write(&lock, "").unwrap();
    assert!(fails(git.run(&hard)).contains("nothing was reset"));
    assert!(read(&git.dir, "a.txt") == "two\n" && git.dir.join("notes").exists());
    fs::remove_file(lock).unwrap();
    assert!(text(git.run(&hard)).contains("git stash"));
    assert_eq!(read(&git.dir, "a.txt"), "one\n");
    git.git(&["stash", "pop"]).unwrap();
    assert_eq!(read(&git.dir, "notes"), "important\n");
}

#[test]
fn switches_to_remote_branches_and_tags() {
    let (git, other, _) = setup();
    other.git(&["switch", "-q", "-c", "feature/x"]).unwrap();
    commit(&other, "x.txt", "x\n");
    text(other.run(&Op::Push(Ref::local("feature/x"))));
    text(git.run(&Op::Fetch));
    text(git.run(&Op::Switch(remote("origin/feature/x"))));
    assert_eq!(git.branch().as_deref(), Some("feature/x"));
    assert_eq!(text(git.run(&Op::Pull)), "Already up to date.");
    text(git.run(&Op::Tag("v1".into(), "HEAD".into())));
    let tag = Ref {
        kind: Kind::Tag,
        ..Ref::local("v1")
    };
    text(git.run(&Op::Push(tag.clone())));
    text(git.run(&Op::Switch(tag)));
    assert_eq!(git.branch(), None);
    for bad in ["-x", "a b", ""] {
        assert!(git.run(&Op::Branch(bad.into(), "HEAD".into())).is_err());
    }
    let seen = refs(
        "HEAD -> refs/heads/dev, tag: refs/tags/v1, refs/remotes/origin/dev, refs/remotes/origin/HEAD",
    );
    let seen: Vec<_> = seen
        .iter()
        .map(|r| (r.kind, r.name.as_str(), r.current))
        .collect();
    let want = [
        (Kind::Local, "dev", true),
        (Kind::Tag, "v1", false),
        (Kind::Remote, "origin/dev", false),
    ];
    assert_eq!(seen, want);
}
