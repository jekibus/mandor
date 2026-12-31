//! Tests choosing the base branch, deleting, and reopening workers.

use std::fs;
use std::path::Path;
use std::process::Command;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use super::{approve, ask, git, propose, setup};
use crate::store::Store;
use crate::tests::wait;
use crate::ui_tests::Ui;

/// Add a remote with `dev` and `release`, with `dev` as the main branch.
fn add_remote(home: &Path) {
    let project = home.join("shop");
    git(home, &["init", "-q", "--bare", "-b", "dev", "remote.git"]);
    let url = home.join("remote.git");
    git(
        &project,
        &["remote", "add", "origin", url.to_str().unwrap()],
    );
    git(
        &project,
        &["push", "-q", "origin", "HEAD:dev", "HEAD:release"],
    );
}

#[test]
fn asks_for_base_branch_and_remembers_it() {
    let (mut ui, home) = setup();
    add_remote(&home);
    propose(&mut ui, "one");
    ui.click("INBOX]");
    ui.shows("(•) dev");
    // Those not shown as buttons are found through [M MORE].
    ui.hides("release");
    ui.click("[M MORE]");
    ui.shows("Pick a base branch");
    ui.app.handle(Event::Paste("rel".into()));
    ui.app.handle(Event::Key(KeyCode::Enter.into()));
    ui.shows("(•) release");
    ui.click("[Y APPROVE]");
    ui.shows("●  one job");
    let saved = Store::load(&home, &home.join(".mandor")).unwrap();
    assert_eq!(saved.workers("alfa")[0].base.as_deref(), Some("release"));

    // Next time that choice is the default, and it can be changed with the arrows.
    propose(&mut ui, "two");
    ui.click("INBOX]");
    ui.shows("(•) release");
    ui.app.handle(Event::Key(KeyCode::Left.into()));
    ui.shows("(•) dev");
}

#[test]
fn deletes_worker_without_losing_commits() {
    let (mut ui, home) = setup();
    add_remote(&home);
    let project = home.join("shop");
    git(&project, &["config", "user.name", "test"]);
    git(&project, &["config", "user.email", "test@example.invalid"]);
    for name in ["empty", "filled"] {
        propose(&mut ui, name);
        approve(&mut ui);
        ui.shows(&format!("●  {name} job"));
    }
    let folder = home.join(".mandor/worktrees/shop");
    fs::write(folder.join("filled/a"), "a").unwrap();
    git(&folder.join("filled"), &["add", "a"]);
    git(&folder.join("filled"), &["commit", "-qm", "a"]);
    fs::write(folder.join("filled/b"), "b").unwrap();
    assert!(ask(&mut ui, &["worker", "stop", "empty"]).ok);

    ui.app.handle(Event::Key(KeyCode::F(7).into()));
    ui.shows("1 uncommitted · 1 unpushed");
    ui.shows("clean");
    ui.click_in(" empty ", "[DEL]");
    ui.shows("All work is already saved");
    ui.click("[Y DEL]");
    wait("deleted", || {
        ui.screen();
        !folder.join("empty").exists()
    });
    ui.shows("Workers (1)");
    ui.click_in(" filled ", "[DEL]");
    ui.shows("is still running and will be stopped");
    ui.shows("LOST");
    ui.click("[ESC CANCEL]");
    assert!(folder.join("filled/b").exists());
    ui.click_in(" filled ", "[DEL]");
    ui.click_when("[Y DEL]");
    ui.shows("Workers (0)");
    assert!(!folder.join("filled").exists());
    // A branch that is safe elsewhere is deleted too, one that was not sent is kept.
    git(&project, &["rev-parse", "--verify", "mandor/filled"]);
    let gone = Command::new("git")
        .current_dir(&project)
        .args(["rev-parse", "--verify", "mandor/empty"])
        .output();
    assert!(!gone.unwrap().status.success());
}

#[test]
fn reopens_old_worker_and_protects_its_leader() {
    let (mut ui, home) = setup();
    propose(&mut ui, "one");
    ui.click("INBOX]");
    ui.shows("No remote");
    ui.click("[Y APPROVE]");
    ui.shows("●  one job");
    let error = ask(&mut ui, &["worker", "push", "one"]);
    assert!(error.text.contains("has no remote"), "{}", error.text);
    ask(&mut ui, &["worker", "stop", "one"]);
    let base = home.join(".mandor");
    let mut store = Store::load(&home, &base).unwrap();
    assert!(store.delete_leader("alfa").is_err());

    let mut ui = Ui::empty(&home);
    ui.app.close_popup();
    ui.app.handle(Event::Key(KeyCode::F(7).into()));
    ui.click(" one ");
    ui.shows("●  one job");
    ui.hides("Workers (");
    ui.shows("worktrees/shop/one");
}

/// Clicking a notification opens the Inbox for a proposal, and the worker's screen for a question.
#[test]
fn clicked_notification_opens_the_right_place() {
    let (mut ui, home) = setup();
    let run = home.join(".mandor/run");
    fs::create_dir_all(&run).unwrap();
    fs::write(run.join("sender"), std::process::id().to_string()).unwrap();
    // Wait until the notification is sent, then click.
    let click = |ui: &mut Ui| {
        std::thread::sleep(std::time::Duration::from_millis(250));
        ui.screen();
        fs::write(run.join("clicked"), "").unwrap();
    };
    propose(&mut ui, "one");
    ui.hides("Inbox (1)");
    click(&mut ui);
    ui.shows("Inbox (1)");
    ui.click("[Y APPROVE]");
    ui.shows("●  one job");
    ui.hides("worktrees/shop/one");

    let store = Store::load(&home, &home.join(".mandor")).unwrap();
    let id = store.workers("alfa")[0].session_id.clone();
    ask(&mut ui, &["hook", &id, "Notification", ""]);
    click(&mut ui);
    ui.shows("worktrees/shop/one");
    assert!(!run.join("clicked").exists());
}

#[test]
fn workers_open_in_auto_mode() {
    let (mut ui, home) = setup();
    propose(&mut ui, "one");
    approve(&mut ui);
    ui.shows("●  one job");
    let store = Store::load(&home, &home.join(".mandor")).unwrap();
    let worker = store.workers("alfa")[0].clone();
    for fresh in [true, false] {
        let args = store.worker_spec(&worker, fresh).unwrap().args;
        let at = args.iter().position(|a| a == "--permission-mode").unwrap();
        assert_eq!(args[at + 1], "auto");
    }
}

#[test]
fn workers_open_at_the_end_stay_visible() {
    let (mut ui, home) = setup();
    for name in ["one", "two"] {
        propose(&mut ui, name);
        approve(&mut ui);
        ui.shows(&format!("●  {name} job"));
    }
    assert!(ask(&mut ui, &["worker", "stop", "two"]).ok);
    ui.shows("○  two job");
    drop(ui);

    // Mandor is opened again. Nothing starts by itself.
    let mut ui = Ui::empty(&home);
    ui.app.close_popup();
    ui.hides("one job");
    ui.click("○  alfa");
    // On a short screen only the newest one, and the rest in the worker list.
    ui.shows("├─ ○  two job");
    ui.shows("└─ ○  +1 more");
    ui.hides("one job");
    ui.click("[MORE]");
    ui.shows("Workers (2)");
    ui.click("[ESC CLOSE]");
    ui.tall(50);
    ui.shows("└─ ○  one job");
    ui.shows("stopped   [OPEN] [DEL]");
    ui.click_below("one job", "[OPEN]");
    ui.shows("[WORKER]");
    ui.shows("●  one job");

    // Closed by the user: it stays too, until it is deleted.
    ui.click_below("one job", "[CLOSE]");
    ui.click("[Y CLOSE]");
    ui.shows("○  one job");
}

#[test]
fn deletes_a_stopped_worker_with_its_commands() {
    let (mut ui, home) = setup();
    ui.tall(50);
    propose(&mut ui, "one");
    approve(&mut ui);
    ui.shows("●  one job");
    let set = |ui: &mut Ui, name: &str, more: &[&str]| {
        let start = [
            "run",
            "set",
            name,
            "--project",
            "shop",
            "--command",
            "sleep 300",
        ];
        let reply = ask(ui, &[&start[..], more].concat());
        if reply.ok {
            approve(ui);
        }
        reply.ok
    };
    assert!(!set(&mut ui, "try", &["--worker", "nobody"]));
    assert!(set(&mut ui, "try", &["--worker", "one"]));
    assert!(set(&mut ui, "dev", &["--service"]));
    let list = |ui: &mut Ui| ask(ui, &["run", "list", "--project", "shop"]).text;
    assert!(list(&mut ui).contains("task, for worker one"));
    assert!(ask(&mut ui, &["run", "start", "try", "--project", "shop"]).ok);
    assert!(ask(&mut ui, &["worker", "stop", "one"]).ok);
    let folder = home.join(".mandor/worktrees/shop/one");

    ui.shows("○  one job");
    ui.click_below("one job", "[DEL]");
    ui.shows("Delete worker one?");
    ui.shows("removed too: try.");
    ui.click("[ESC CANCEL]");
    assert!(folder.exists() && list(&mut ui).contains("try [running]"));
    ui.click_below("one job", "[DEL]");
    ui.click_when("[Y DEL]");
    ui.hides("one job");
    wait("deleted", || {
        ui.screen();
        !folder.exists()
    });
    wait("command removed", || {
        ui.screen();
        !list(&mut ui).contains("try")
    });
    assert!(list(&mut ui).contains("dev"));
    ui.hides("one job");
}

#[test]
fn renames_a_leader_while_it_works() {
    let (mut ui, home) = setup();
    ui.size(150, 50);
    let typed = |ui: &mut Ui, text: &str| {
        ui.click_when("[RENAME]");
        ui.app.handle(Event::Key(KeyEvent::new(
            KeyCode::Char('u'),
            KeyModifiers::CONTROL,
        )));
        ui.app.handle(Event::Paste(text.into()));
        ui.click("[ENTER SAVE]");
    };
    ui.click_when("[DETAILS]");
    propose(&mut ui, "one");
    typed(&mut ui, "Cutoff fix");
    ui.shows("●  Cutoff fix job");
    // Also in what was already waiting. The leader itself still works under its first name.
    ui.click("INBOX]");
    ui.shows("Leader   Cutoff fix");
    ui.click("[Y APPROVE]");
    ui.shows("●  one job");
    assert!(ask(&mut ui, &["worker", "list"]).text.contains("one"));
    let news = "stopped here";
    ask(&mut ui, &["hook", "", "StopFailure", news]);

    let mut store = Store::load(&home, &home.join(".mandor")).unwrap();
    assert_eq!(store.workers("alfa").len(), 1);
    assert!(store.leader_dir("alfa").is_dir());
    let spec = store.resume_leader("alfa").unwrap();
    assert!(spec.cwd.ends_with("leaders/alfa") && spec.name == "Cutoff fix job");
    // A new leader cannot take its name, and it cannot take that of another.
    let choices = store.choices().clone();
    assert_eq!(
        store
            .new_leader("Cutoff-fix", choices)
            .unwrap()
            .leader
            .unwrap(),
        "Cutoff-fix"
    );
    assert!(store.rename_leader("alfa", "Cutoff-fix").is_err());
    assert!(store.rename_leader("alfa", &"x".repeat(41)).is_err());

    // Closed, it keeps the name. Empty brings back the first one.
    ui.click_below("●  Cutoff fix", "[CLOSE]");
    ui.shows("Close Cutoff fix job?");
    ui.click("[Y CLOSE]");
    ui.click_when("○  Cutoff fix");
    ui.shows("●  Cutoff fix job");
    typed(&mut ui, "");
    ui.shows("●  alfa job");
}
