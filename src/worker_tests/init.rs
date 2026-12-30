//! Tests creating git in a project folder that has none.

use std::fs;

use super::{ask, git, propose, setup};
use crate::tests::wait;
use crate::worker::{git as run, init};

#[test]
fn asks_to_create_git_then_proposes_the_workers() {
    let (mut ui, home) = setup();
    let project = home.join("shop");
    fs::remove_dir_all(project.join(".git")).unwrap();
    fs::write(project.join("notes.txt"), "hello").unwrap();
    fs::write(project.join(".env"), "SECRET=1").unwrap();
    let reply = propose(&mut ui, "one");
    assert!(
        reply.ok && reply.text.contains("no usable git"),
        "{}",
        reply.text
    );
    assert!(propose(&mut ui, "two").ok);
    assert!(!propose(&mut ui, "one").ok, "same name");

    ui.click("INBOX]");
    ui.shows("This folder has no git");
    ui.shows("Create git here? 1 file (");
    ui.shows("  .env");
    ui.click("[ESC LATER]");
    assert!(!project.join(".git").exists());

    // Agreeing once is enough for both workers, and each one is still approved by itself.
    ui.click("INBOX]");
    ui.click("[Y CREATE GIT]");
    // The question for the other worker is open when it is no longer needed.
    ui.click("INBOX]");
    wait("both workers proposed", || {
        let screen = ui.screen();
        screen.matches("new worker").count() == 2
    });
    ui.hides("Inbox (");
    let list = ask(&mut ui, &["worker", "list"]).text;
    assert_eq!(list.matches("waiting for approval").count(), 2, "{list}");
    assert_eq!(run(&project, &["ls-files"]).unwrap(), "notes.txt\n");
    ui.click("INBOX]");
    ui.shows("(•) main");
    ui.click("[Y APPROVE]");
    ui.shows("●  one job");
    let copy = home.join(".mandor/worktrees/shop/one");
    assert_eq!(fs::read_to_string(copy.join("notes.txt")).unwrap(), "hello");
    // Copied like in any other project, but not part of git.
    assert!(copy.join(".env").exists());
}

#[test]
fn creates_git_only_where_it_is_missing() {
    let (_ui, home) = setup();
    let project = home.join("shop");
    assert_eq!(init::question(&project).unwrap(), None);

    // A folder the parent ignores would be missing from the worker's copy.
    let inner = project.join("backup/flows [1]");
    fs::create_dir_all(inner.join("node_modules/x")).unwrap();
    fs::create_dir_all(inner.join("own*")).unwrap();
    fs::write(inner.join("node_modules/x/i.js"), "x").unwrap();
    fs::write(inner.join("a [b].json"), "{}").unwrap();
    fs::write(inner.join("built.log"), "log").unwrap();
    fs::write(inner.join("prod.pem"), "key").unwrap();
    fs::write(inner.join(".env.example"), "A=").unwrap();
    fs::write(inner.join(".gitignore"), "*.log\n!prod.pem\n").unwrap();
    git(&inner.join("own*"), &["init", "-q"]);
    let error = init::question(&inner).unwrap_err().to_string();
    assert!(error.contains("commit them there first"), "{error}");
    fs::write(project.join(".gitignore"), "backup\n").unwrap();

    let text = init::question(&inner).unwrap().unwrap();
    assert!(text.contains("3 files"), "{text}");
    for name in ["  prod.pem", "  node_modules/", "own git:\n  own*/"] {
        assert!(text.contains(name), "{name} in {text}");
    }
    assert!(!inner.join(".git").exists());
    init::create(&inner).unwrap();
    let files = run(&inner, &["ls-files"]).unwrap();
    assert_eq!(files, ".env.example\n.gitignore\na [b].json\n");
    assert!(inner.join("own*/.git").exists() && inner.join("prod.pem").exists());
    assert_eq!(init::question(&inner).unwrap(), None);
    // Once more changes nothing.
    init::create(&inner).unwrap();
    assert_eq!(
        run(&inner, &["rev-list", "--count", "HEAD"]).unwrap(),
        "1\n"
    );
}

#[test]
fn an_empty_git_gets_its_first_commit() {
    let home = crate::tests::temp_dir();
    git(&home, &["init", "-q", "-b", "work"]);
    fs::write(home.join("a"), "a").unwrap();
    let text = init::question(&home).unwrap().unwrap();
    assert!(
        text.contains("still empty") && text.contains("1 file ("),
        "{text}"
    );
    git(&home, &["add", "a"]);
    let error = init::question(&home).unwrap_err().to_string();
    assert!(error.contains("make the first commit"), "{error}");
    git(&home, &["rm", "-q", "--cached", "a"]);
    init::create(&home).unwrap();
    assert_eq!(run(&home, &["branch", "--show-current"]).unwrap(), "work\n");
}
