//! Tests [APPROVE ALL] in the Inbox dialog.

use std::fs;
use std::path::Path;
use std::process::Command;

use super::{approve, ask, propose, setup};
use crate::store::Store;
use crate::ui_tests::Ui;

fn set(ui: &mut Ui, name: &str, flags: &[&str]) {
    let command = format!("echo {name} >> .env.ran");
    let args = ["run", "set", name, "--project", "shop", "--command"];
    let reply = ask(ui, &[&args[..], &[&command], flags].concat());
    assert!(reply.ok, "{}", reply.text);
}

fn commit(ui: &mut Ui, tree: &Path, name: &str) {
    fs::write(tree.join(name), "text\n").unwrap();
    let args = ["worker", "commit", "one", "--file", name, "--message", name];
    let reply = ask(ui, &args);
    assert!(reply.ok, "{}", reply.text);
}

fn log(tree: &Path) -> String {
    let mut git = Command::new("git");
    let out = git.current_dir(tree).args(["log", "--format=%s"]).output();
    String::from_utf8(out.unwrap().stdout).unwrap()
}

#[test]
fn approves_only_what_was_shown() {
    let (mut ui, home) = setup();
    let runs = |home: &Path| {
        let store = Store::load(home, &home.join(".mandor")).unwrap();
        let runs = store.runs(&home.join("shop")).to_vec();
        runs.into_iter().map(|r| r.name).collect::<Vec<_>>()
    };
    set(&mut ui, "ship", &["--ask"]);
    approve(&mut ui);
    ask(&mut ui, &["run", "start", "ship", "--project", "shop"]);
    propose(&mut ui, "one");
    set(&mut ui, "aa", &[]);
    // One alone is simply opened.
    ui.click("[OPEN]");
    ui.shows("Inbox: 3 waiting");
    ui.hides("[A APPROVE ALL]");
    ui.click("[ESC CLOSE]");
    set(&mut ui, "bb", &["--ask"]);

    ui.click("[OPEN]");
    ui.click("[A APPROVE ALL]");
    ui.shows("Approve these 2?");
    ui.shows("Not included, to decide one by one: 2.");
    ui.shows("echo aa >> .env.ran");
    ui.click("[ESC CANCEL]");
    ui.shows("Inbox: 4 waiting");
    assert_eq!(runs(&home), ["ship"]);

    ui.click("[A APPROVE ALL]");
    ui.shows("[Y APPROVE 2]");
    // Proposed while the user is reading, so it is not part of the answer.
    set(&mut ui, "cc", &[]);
    ui.click("[Y APPROVE 2]");
    ui.shows("Inbox: 3 waiting");
    assert_eq!(runs(&home), ["ship", "aa", "bb"]);
    assert!(!home.join("shop/.env.ran").exists(), "nothing was started");
}

#[test]
fn commits_stay_in_order_and_stop_at_a_failure() {
    let (mut ui, home) = setup();
    propose(&mut ui, "one");
    approve(&mut ui);
    ui.shows("●  one job");
    let tree = home.join(".mandor/worktrees/shop/one");
    for name in ["a", "b"] {
        commit(&mut ui, &tree, name);
    }
    ui.click("[OPEN]");
    ui.click("[A APPROVE ALL]");
    ui.click("[Y APPROVE 2]");
    ui.hides("Inbox:");
    assert_eq!(log(&tree), "b\na\nfirst\n");

    for name in ["c", "d"] {
        commit(&mut ui, &tree, name);
    }
    // The branch moved, so the first one fails and the second has nothing to build on.
    super::git(&tree, &["commit", "-q", "--allow-empty", "-m", "moved"]);
    ui.click("[OPEN]");
    ui.click("[A APPROVE ALL]");
    ui.click("[Y APPROVE 2]");
    ui.shows(" Failed ");
    ui.click("[ESC CLOSE]");
    ui.hides(" Failed ");
    ui.hides("INBOX (");
    assert_eq!(log(&tree), "moved\nb\na\nfirst\n");
}
