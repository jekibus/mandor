//! Tests the worker flow: the leader's proposal, the Inbox, news, and stopping workers.

mod account;
mod batch;
mod branch;
mod check;
mod continue_pr;
mod deliver;
mod edit;
mod fetch;
mod files;
mod gitops;
mod init;
mod language;
mod layout;
mod limits;
mod manage;
mod phone;
mod runs;
mod switch;
mod terms;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};

use crossterm::event::{Event, KeyCode};

use crate::ipc::{Reply, Request};
use crate::store::{Choices, Project, Store};
use crate::tests::{temp_dir, wait};
use crate::ui_tests::Ui;

fn git(dir: &Path, args: &[&str]) {
    let user = [
        "-c",
        "user.name=test",
        "-c",
        "user.email=test@example.invalid",
    ];
    let out = Command::new("git")
        .current_dir(dir)
        .args(user)
        .args(args)
        .output();
    assert!(out.unwrap().status.success(), "git {args:?}");
}

/// Leader "alfa" with the project "shop" and at most two workers.
fn setup() -> (Ui, PathBuf) {
    setup_with(&["job"], &["job"])
}

/// `accounts` are on the laptop, `allowed` are checked for that project.
fn setup_with(accounts: &[&str], allowed: &[&str]) -> (Ui, PathBuf) {
    let home = temp_dir().canonicalize().unwrap();
    let project = home.join("shop");
    fs::create_dir_all(&project).unwrap();
    for name in accounts {
        fs::create_dir_all(home.join(format!(".claude-{name}"))).unwrap();
    }
    git(&project, &["init", "-q"]);
    git(&project, &["commit", "-q", "--allow-empty", "-m", "first"]);
    let choices = Choices {
        leader_account: "job".into(),
        projects: vec![Project {
            path: project,
            enabled: true,
            worker_accounts: allowed.iter().map(|a| a.to_string()).collect(),
        }],
        max_workers: 2,
    };
    let mut store = Store::load(&home, &home.join(".mandor")).unwrap();
    store.new_leader("alfa", choices).unwrap();
    let mut ui = Ui::empty(&home);
    ui.app.close_popup();
    ui.click("○  alfa");
    ui.shows("●  alfa job");
    // Claude is ready for typing.
    ui.shows("❯");
    (ui, home)
}

fn send(ui: &mut Ui, args: &[&str]) -> Receiver<Reply> {
    let (tx, rx) = channel();
    let request = Request {
        leader: "alfa".into(),
        args: args.iter().map(|s| s.to_string()).collect(),
    };
    ui.app.request(&request, tx);
    rx
}

fn ask(ui: &mut Ui, args: &[&str]) -> Reply {
    let rx = send(ui, args);
    let mut reply = None;
    wait("answer", || {
        ui.screen();
        reply = rx.try_recv().ok();
        reply.is_some()
    });
    reply.unwrap()
}

fn approve(ui: &mut Ui) {
    ui.click("INBOX]");
    ui.click("[Y APPROVE]");
}

fn propose(ui: &mut Ui, name: &str) -> Reply {
    let task = [
        "--project",
        "shop",
        "--name",
        name,
        "--issue",
        "none",
        "--task",
        "do this",
    ];
    ask(ui, &[&["worker", "new"][..], &task].concat())
}

#[test]
fn worker_starts_only_after_approval() {
    let (mut ui, home) = setup();
    let worktree = home.join(".mandor/worktrees/shop/login");
    assert!(propose(&mut ui, "login").ok);
    assert!(!propose(&mut ui, "login").ok, "same name");
    let news = send(&mut ui, &["worker", "wait"]);
    assert!(news.try_recv().is_err());
    // Typing "y" to the leader must not approve anything.
    ui.app.handle(Event::Key(KeyCode::Char('y').into()));
    assert!(!worktree.exists());

    ui.click("INBOX]");
    ui.shows("do this");
    ui.click("[ESC LATER]");
    assert!(!worktree.exists());
    ui.click("INBOX]");
    ui.click("[Y APPROVE]");
    ui.shows("●  login job");
    assert!(worktree.join(".git").is_file());
    assert!(news.try_recv().unwrap().text.contains("approved"));
    // The leader stays in view, until the worker is clicked.
    ui.hides("do this");
    ui.click("●  login");
    ui.shows("do");
}

#[test]
fn leader_hears_from_worker_and_stops_it() {
    let (mut ui, home) = setup();
    propose(&mut ui, "one");
    propose(&mut ui, "two");
    assert!(
        propose(&mut ui, "three")
            .text
            .contains("2 workers are already")
    );
    ui.click("INBOX]");
    ui.app.handle(Event::Key(KeyCode::Char('y').into()));
    ui.click("INBOX]");
    ui.app.handle(Event::Key(KeyCode::Char('r').into()));
    ui.shows("●  one job");
    let news = ask(&mut ui, &["worker", "wait"]).text;
    assert!(
        news.contains("[worker one] Proposal (new worker) approved"),
        "{news}"
    );
    assert!(news.contains("[worker two] The user rejected"), "{news}");

    let store = Store::load(&home, &home.join(".mandor")).unwrap();
    let workers = store.workers("alfa");
    assert_eq!(workers.len(), 1);
    let id = workers[0].session_id.clone();
    ask(&mut ui, &["hook", &id, "Stop", "already done"]);
    assert!(
        ask(&mut ui, &["worker", "wait"])
            .text
            .contains("already done")
    );
    assert_eq!(
        ask(&mut ui, &["worker", "read", "one"]).text,
        "already done"
    );
    assert!(ask(&mut ui, &["worker", "list"]).text.contains("one [done"));

    ui.click("●  one");
    assert!(ask(&mut ui, &["worker", "send", "one", "next message"]).ok);
    ui.shows("next message");
    assert!(ask(&mut ui, &["worker", "stop", "one"]).ok);
    ui.hides("●  one");
    assert!(
        ask(&mut ui, &["worker", "list"])
            .text
            .contains("one [stopped]")
    );
    assert!(workers[0].worktree.exists());
    assert!(!ask(&mut ui, &["worker", "read", "other"]).ok);
}

#[test]
fn commits_need_approval_one_by_one() {
    let (mut ui, home) = setup();
    propose(&mut ui, "one");
    ui.click("INBOX]");
    ui.click("[Y APPROVE]");
    ui.shows("●  one job");
    let project = home.join("shop");
    git(&project, &["config", "user.name", "test"]);
    git(&project, &["config", "user.email", "test@example.invalid"]);
    let worktree = home.join(".mandor/worktrees/shop/one");
    let count = || {
        let mut cmd = Command::new("git");
        cmd.current_dir(&worktree)
            .args(["rev-list", "--count", "HEAD"]);
        let out = cmd.output().unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    };
    for name in ["a", "b", "c"] {
        fs::write(worktree.join(name), format!("text-{name}\n")).unwrap();
        let line = ["worker", "commit", "one", "--file", name, "--message", name];
        assert!(ask(&mut ui, &line).ok);
    }
    assert!(
        !ask(&mut ui, &["worker", "push", "one"]).ok,
        "the commit is still undecided"
    );
    ui.click("INBOX]");
    ui.shows("Inbox (3): commit");
    for _ in 0..12 {
        ui.app.handle(Event::Key(KeyCode::Down.into()));
    }
    ui.shows("+text-a");
    ui.hides("text-b");
    ui.click("[Y APPROVE]");
    assert_eq!(count(), "2");
    // Rejecting the second also cancels the third, because it builds on it.
    ui.click("INBOX]");
    for _ in 0..12 {
        ui.app.handle(Event::Key(KeyCode::Down.into()));
    }
    ui.shows("+text-b");
    ui.click("[R REJECT]");
    assert_eq!(count(), "2");
    ui.click("INBOX]");
    ui.hides("Inbox (");
    assert!(worktree.join("c").exists());
}

#[test]
fn alerts_can_be_muted_and_marks_waiting_leader() {
    let (mut ui, home) = setup();
    let muted = || Store::load(&home, &home.join(".mandor")).unwrap().muted();
    assert!(!muted());
    ui.click("NOTIF]");
    assert!(muted());
    let awake = || Store::load(&home, &home.join(".mandor")).unwrap().awake();
    assert!(awake());
    ui.click("[AWAKE]");
    assert!(!awake());
    ask(&mut ui, &["hook", "", "Notification", ""]);
    wait("mark", || ui.screen().contains("NEEDS ANSWER"));
    ask(&mut ui, &["hook", "", "Stop", ""]);
    ui.hides("NEEDS ANSWER");
}

/// A leader's message must not answer the permission dialog the worker is showing.
#[test]
fn message_waits_while_worker_shows_a_question() {
    let (mut ui, _) = setup();
    propose(&mut ui, "one");
    approve(&mut ui);
    ui.click_when("●  one");
    let say = |ui: &mut Ui, text: &str| {
        ui.app.handle(Event::Paste(text.into()));
        ui.app.handle(Event::Key(KeyCode::Enter.into()));
        ui.shows(text);
    };
    say(&mut ui, "❯ 1. Yes");
    let message = ["worker", "send", "one", "message-important"];
    assert!(ask(&mut ui, &message).text.contains("held"));
    std::thread::sleep(std::time::Duration::from_millis(1800));
    ui.hides("message-important");
    say(&mut ui, "❯\u{a0}");
    ui.shows("message-important");
}
