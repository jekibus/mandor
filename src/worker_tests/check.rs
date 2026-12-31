//! Tests the check before a commit, from proposing its command to the result in the Inbox.

use std::fs;
use std::path::PathBuf;

use crossterm::event::{Event, KeyCode};

use super::{approve, ask, git, propose, setup, wait};
use crate::store::Store;
use crate::ui_tests::Ui;

/// Worker "one" that has finished its task.
fn finished() -> (Ui, PathBuf) {
    let (mut ui, home) = setup();
    propose(&mut ui, "one");
    approve(&mut ui);
    ui.shows("●  one job");
    let project = home.join("shop");
    git(&project, &["config", "user.name", "test"]);
    git(&project, &["config", "user.email", "test@example.invalid"]);
    let store = Store::load(&home, &home.join(".mandor")).unwrap();
    let id = store.workers("alfa")[0].session_id.clone();
    ask(&mut ui, &["hook", &id, "Stop", "finished"]);
    ask(&mut ui, &["worker", "wait"]);
    (ui, home)
}

/// Fails if there is a file `broken`, and waits while there is an `.env.hold`. `.env*` files
/// are not committed, so they can be used to record how many times the check ran.
const CHECK: &str = "echo x >> .env.ran; while [ -e .env.hold ]; do sleep 0.05; done; \
if [ -e broken ]; then echo something is broken; exit 1; fi";

#[test]
fn commit_reaches_inbox_only_after_check() {
    let (mut ui, home) = finished();
    let project = home.join("shop");
    let dir = home.join(".mandor/worktrees/shop/one");
    let commit = ["worker", "commit", "one"];
    let all = [&commit[..], &["--message", "all"]].concat();
    let part = |name| [&commit[..], &["--file", name, "--message", name]].concat();
    let news = |ui: &mut _| ask(ui, &["worker", "wait"]).text;

    // No check yet: still possible, but with a warning.
    fs::write(dir.join("a"), "a").unwrap();
    assert!(ask(&mut ui, &all).text.contains("check set"));
    ui.click("INBOX]");
    ui.shows("!! No check is set for this project.");
    ui.click("[R REJECT]");
    news(&mut ui);

    let set = ["check", "set", "--project", "shop", "--command", CHECK];
    assert!(ask(&mut ui, &set).ok);
    assert!(!ask(&mut ui, &set).ok, "still waiting");
    ui.click("INBOX]");
    ui.shows("check before commits");
    ui.shows("Current check: none");
    ui.hides("Worker   ");
    ui.click("[Y APPROVE]");
    let store = Store::load(&home, &home.join(".mandor")).unwrap();
    assert_eq!(store.check(&project).unwrap(), CHECK);
    assert!(news(&mut ui).contains("approved"));

    // Failed: it does not enter the Inbox, and the leader gets the output.
    fs::write(dir.join("broken"), "").unwrap();
    assert!(ask(&mut ui, &all).ok);
    let text = news(&mut ui);
    assert!(text.contains("exit code 1") && text.contains("something is broken"));
    ui.click("INBOX]");
    ui.hides("Inbox (");
    let skip = [&commit[..], &["--no-check", "--message", "force"]].concat();
    assert!(ask(&mut ui, &skip).ok);
    ui.click("INBOX]");
    ui.shows("!! The leader skipped the check");
    ui.click("[R REJECT]");
    news(&mut ui);

    // Two commits from the same folder only need one check.
    fs::remove_file(dir.join("broken")).unwrap();
    fs::write(dir.join("b"), "b").unwrap();
    fs::write(dir.join(".env.hold"), "").unwrap();
    fs::remove_file(dir.join(".env.ran")).unwrap();
    assert!(ask(&mut ui, &part("a")).ok);
    ui.shows("checking");
    assert!(ask(&mut ui, &part("b")).ok);
    assert!(!ask(&mut ui, &["worker", "push", "one"]).ok);
    fs::write(dir.join("c"), "c").unwrap();
    assert!(!ask(&mut ui, &part("c")).ok, "the folder content changed");
    fs::remove_file(dir.join("c")).unwrap();
    ui.click("INBOX]");
    ui.hides("Inbox (");
    fs::remove_file(dir.join(".env.hold")).unwrap();
    assert!(news(&mut ui).contains("passed"));
    ui.click("INBOX]");
    ui.shows("Inbox (2): commit");
    ui.shows("· passed ·");
    ui.shows("The proposal holds only part of it.");
    ui.click("[Y APPROVE]");
    approve(&mut ui);
    let runs = fs::read_to_string(dir.join(".env.ran")).unwrap();
    assert_eq!(runs.lines().count(), 1);
}

#[test]
fn deleting_worker_cancels_its_check() {
    let (mut ui, home) = finished();
    let set = ["check", "set", "--project", "shop", "--command", "sleep 60"];
    ask(&mut ui, &set);
    approve(&mut ui);
    let dir = home.join(".mandor/worktrees/shop/one");
    fs::write(dir.join("a"), "a").unwrap();
    let commit = ["worker", "commit", "one", "--message", "a"];
    assert!(ask(&mut ui, &commit).ok);
    ui.shows("checking");
    ui.app.handle(Event::Key(KeyCode::F(7).into()));
    ui.click("[DEL]");
    ui.shows("[Y DEL]");
    ui.click("[Y DEL]");
    wait("worktree deleted", || {
        ui.screen();
        !dir.exists()
    });
    ui.app.close_popup();
    ui.click("INBOX]");
    ui.hides("Inbox (");
}
