//! Tests `[ACCOUNT]`: a leader and its workers move together, and only what may move.

use std::path::Path;

use crossterm::event::{Event, KeyCode};

use super::{approve, ask, setup_with};
use crate::store::Store;
use crate::ui_tests::Ui;

/// Accounts of the leader and of its workers, by name.
fn accounts(home: &Path) -> Vec<String> {
    let store = Store::load(home, &home.join(".mandor")).unwrap();
    let workers = store.workers("alfa").into_iter();
    let workers = workers.map(|w| format!("{} {}", w.name, w.account));
    let leader = format!("alfa {}", store.leader_account("alfa").unwrap());
    [leader].into_iter().chain(workers).collect()
}

fn key(ui: &mut Ui, code: KeyCode) {
    ui.app.handle(Event::Key(code.into()));
}

/// Worker "one" works, worker "two" is stopped.
fn setup(allowed: &[&str]) -> (Ui, std::path::PathBuf) {
    let (mut ui, home) = setup_with(&["job", "me"], allowed);
    ui.tall(40);
    for name in ["one", "two"] {
        let new =
            format!("worker new --project shop --name {name} --account job --issue none --task x");
        let new: Vec<_> = new.split(' ').collect();
        let reply = ask(&mut ui, &new);
        assert!(reply.ok, "{}", reply.text);
        approve(&mut ui);
        ui.shows(&format!("●  {name} job"));
    }
    assert!(ask(&mut ui, &["worker", "stop", "two"]).ok);
    ui.shows("○  two job");
    ui.click("●  alfa");
    ui.click("RIGHT]");
    ui.click("[DETAILS]");
    (ui, home)
}

#[test]
fn leader_and_workers_move_together() {
    let (mut ui, home) = setup(&["job", "me"]);
    let store = Store::load(&home, &home.join(".mandor")).unwrap();
    let id = store.workers("alfa")[0].session_id.clone();
    ask(&mut ui, &["hook", &id, "Notification", "a question"]);
    ui.click("[ACCOUNT]");
    ui.shows("alfa now uses job");
    ui.shows("(•) me");
    ui.shows("[x] Also move its workers (2)");
    ui.shows("Stopped halfway, then asked to continue: 1.");
    ui.click("[ESC CANCEL]");
    assert_eq!(accounts(&home), ["alfa job", "one job", "two job"]);

    ui.click("[ACCOUNT]");
    ui.click("[Y MOVE 3]");
    ui.shows("●  alfa me");
    ui.shows("●  one me");
    // Opening a stopped worker stays the user's choice.
    ui.shows("○  two me");
    assert_eq!(accounts(&home), ["alfa me", "one me", "two me"]);
    // Only the one that was stopped halfway is told to go on.
    ui.hides("You were moved");
    ui.click("●  one me");
    ui.shows("You were moved to another account");
    ui.shows("[ACCOUNT]");
}

#[test]
fn workers_can_stay_or_have_to() {
    let (mut ui, home) = setup(&["job", "me"]);
    ui.click("[ACCOUNT]");
    ui.click("[x] Also move");
    ui.click("[Y MOVE]");
    ui.shows("●  alfa me");
    assert_eq!(accounts(&home), ["alfa me", "one job", "two job"]);
    // Later only the workers: the leader is already there.
    ui.click("[ACCOUNT]");
    ui.click("( ) me");
    ui.shows("alfa stays: already there.");
    ui.click("[Y MOVE 2]");
    ui.shows("●  one me");
    ui.shows("○  two me");

    let (mut ui, home) = setup(&["job"]);
    ui.click("[ACCOUNT]");
    ui.shows("!! me is not checked for project shop.");
    ui.shows("not checked for its project");
    ui.click("[Y MOVE]");
    ui.shows("●  alfa me");
    assert_eq!(accounts(&home), ["alfa me", "one job", "two job"]);
}

#[test]
fn accounts_for_workers_change_while_the_leader_is_open() {
    let (mut ui, home) = setup(&["job"]);
    let allowed = || {
        let store = Store::load(&home, &home.join(".mandor")).unwrap();
        store.worker_accounts("alfa", &home.join("shop"))
    };
    ui.click("[ACCOUNTS]");
    ui.shows("Accounts for workers");
    // The first box is "job", the second one "me".
    ui.click("[ ]");
    ui.click("[ESC CANCEL]");
    assert_eq!(allowed(), ["job"]);

    ui.click("[ACCOUNTS]");
    ui.click("[x]");
    ui.click("[ENTER SAVE]");
    ui.shows("Pick an account for shop.");
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Char(' '));
    key(&mut ui, KeyCode::Enter);
    ui.hides("Accounts for workers");
    assert_eq!(allowed(), ["me"]);
    // A worker keeps its account until the user moves it, and now it may.
    assert_eq!(accounts(&home), ["alfa job", "one job", "two job"]);
    ui.click("[ACCOUNT]");
    ui.click("[Y MOVE 3]");
    ui.shows("●  one me");
    ui.shows("○  two me");
    assert_eq!(accounts(&home), ["alfa me", "one me", "two me"]);
}

#[test]
fn proposed_worker_leaves_an_unchecked_account() {
    let (mut ui, home) = setup(&["job"]);
    let new = "worker new --project shop --name three --account job --issue none --task x";
    let new: Vec<_> = new.split(' ').collect();
    assert!(ask(&mut ui, &new).ok);
    ui.click("[ACCOUNTS]");
    ui.click("[x]");
    key(&mut ui, KeyCode::Right);
    key(&mut ui, KeyCode::Char(' '));
    ui.click("[ENTER SAVE]");
    approve(&mut ui);
    ui.shows("●  three me");
    assert_eq!(accounts(&home)[3], "three me");
}
