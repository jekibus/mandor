//! Tests old leaders: resuming, deleting, and closing.

use std::fs;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use super::fake_home;
use crate::store::Store;
use crate::ui_tests::Ui;

#[test]
fn resumes_last_conversation() {
    let home = fake_home();
    let mut ui = Ui::empty(&home);
    ui.app.close_popup();
    ui.click("[ADD]");
    ui.click("dev/");
    ui.click("alfa/");
    ui.click("[TAB PICK alfa");
    ui.click("[NEW]");
    ui.shows("--session-id");
    // Mandor is reopened after there was a conversation, and its ID has changed.
    let cwd = home.join(".mandor/leaders/alfa");
    let name = cwd
        .to_string_lossy()
        .replace(|c: char| !c.is_ascii_alphanumeric(), "-");
    let dir = home.join(".claude-job/projects").join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("id-new.jsonl"), "{\"type\":\"user\"}").unwrap();
    let mut ui = Ui::empty(&home);
    ui.app.close_popup();
    // The form and leader list are shown, but no session is opened automatically.
    ui.shows("PAST LEADERS");
    ui.shows("[ADD]");
    ui.hides("SESSIONS");
    ui.hides("[CANCEL]");
    ui.click("○  alfa");
    ui.shows("--resume id-new --add-dir");
    ui.shows("●  alfa job");
    ui.hides("[ADD]");

    // Stopped by a problem: its message stays readable, and it can be reopened.
    let interrupt = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    ui.app.handle(Event::Key(interrupt));
    ui.shows("Session alfa job stopped.");
    ui.shows("--resume id-new");
    ui.click("[ENTER REOPEN");
    ui.hides("stopped");
    ui.shows("●  alfa job");
    ui.app.handle(Event::Key(interrupt));
    ui.click_when("[ESC CLOSE]");
    ui.shows("○  alfa");
    ui.click("○  alfa");
    ui.shows("--resume id-new");

    // The stopped session is closed with its button, then back to the start screen.
    ui.app.handle(Event::Key(KeyEvent::new(
        KeyCode::Char('c'),
        KeyModifiers::CONTROL,
    )));
    ui.shows("stopped");
    ui.click_below("●  alfa", "[CLOSE]");
    ui.shows("○  alfa");
    ui.hides("SESSIONS");

    // By keyboard: search, then Enter.
    ui.app.handle(Event::Key(KeyCode::F(4).into()));
    ui.app.handle(Event::Paste("alfa".into()));
    ui.app.handle(Event::Key(KeyCode::Enter.into()));
    ui.shows("●  alfa job");
}

#[test]
fn deletes_leader_after_asking() {
    let home = fake_home();
    let base = home.join(".mandor");
    let mut store = Store::load(&home, &base).unwrap();
    let choices = crate::store::Choices {
        leader_account: "job".into(),
        ..Default::default()
    };
    for name in ["empty", "filled", "opened"] {
        store.new_leader(name, choices.clone()).unwrap();
    }
    fs::write(base.join("leaders/filled/notes.md"), "important").unwrap();
    fs::create_dir_all(base.join("trash/filled")).unwrap();
    // Conversations of two leaders, one of them also in another account.
    let talk = |account: &str, leader: &str, id: &str| {
        let cwd = base.join("leaders").join(leader);
        let name = cwd.to_string_lossy();
        let name = name.replace(|c: char| !c.is_ascii_alphanumeric(), "-");
        let dir = home.join(account).join("projects").join(name);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(id).with_extension("jsonl");
        fs::write(&file, format!("{{\"cwd\":{cwd:?}}}\n")).unwrap();
        file
    };
    let gone = [
        talk(".claude-job", "filled", "a"),
        talk(".claude-job", "filled", "b"),
        talk(".claude-sc", "filled", "a"),
    ];
    let kept = talk(".claude-job", "opened", "c");

    let mut ui = Ui::empty(&home);
    ui.app.close_popup();
    ui.click("Name");
    ui.app.handle(Event::Paste("my task".into()));
    ui.click_below("○  empty", "[DEL]");
    ui.shows("Delete empty?");
    ui.shows("Its Claude conversations are deleted too.");
    ui.click("[ESC CANCEL]");
    // The form content is not lost.
    ui.shows("my task");
    assert!(base.join("leaders/empty").exists());
    assert!(gone.iter().all(|file| file.exists()));
    ui.click_below("○  empty", "[DEL]");
    ui.click("[Y DEL]");
    ui.hides("○  empty");
    ui.shows("my task");
    assert!(!base.join("leaders/empty").exists());

    ui.click("○  opened");
    ui.shows("●  opened");
    ui.shows("PAST LEADERS");
    ui.click_below("○  filled", "[DEL]");
    ui.app.handle(Event::Key(KeyCode::Char('y').into()));
    ui.hides("filled");
    let note = fs::read_to_string(base.join("trash/filled-2/notes.md")).unwrap();
    assert_eq!(note, "important");
    assert!(gone.iter().all(|file| !file.exists()));
    assert!(kept.exists());
    let left = Store::load(&home, &base).unwrap().leaders();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].name, "opened");
}

/// A normal exit (Ctrl+D makes `cat` finish): go to the other session,
/// then to the start screen.
#[test]
fn normal_exit_closes_session() {
    let mut ui = Ui::new();
    let end = Event::Key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL));
    ui.shows("text-one");
    ui.app.handle(end.clone());
    ui.shows("text-two");
    ui.app.handle(end);
    ui.shows("New leader");
    ui.hides("SESSIONS");
}

/// A name that was used before must not bring back an old conversation.
#[test]
fn new_leader_never_resumes_old_conversation() {
    let home = fake_home();
    let mut store = Store::load(&home, &home.join(".mandor")).unwrap();
    let cwd = home.canonicalize().unwrap().join(".mandor/leaders/alfa");
    let name = cwd.to_string_lossy();
    let name = name.replace(|c: char| !c.is_ascii_alphanumeric(), "-");
    let dir = home.join(".claude-job/projects").join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("old.jsonl"), "{\"type\":\"user\"}").unwrap();
    let choices = crate::store::Choices {
        leader_account: "job".into(),
        ..Default::default()
    };
    let spec = store.new_leader("alfa", choices).unwrap();
    assert_eq!(spec.args[0], "--session-id");
    assert_eq!(store.resume_leader("alfa").unwrap().args[1], "old");
}
