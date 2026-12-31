//! Tests creating a leader through the popup, from the click to the saved settings.

mod old;

use std::fs;

use crossterm::event::{Event, KeyCode};
use ratatui::layout::Rect;

use crate::app::App;
use crate::bar::Action;
use crate::session::{Session, Size, Spec};
use crate::store::Store;
use crate::tests::temp_dir;
use crate::ui_tests::Ui;

/// A fake home with two accounts and two project folders.
fn fake_home() -> std::path::PathBuf {
    let home = temp_dir().canonicalize().unwrap();
    for dir in [".claude-job", ".claude-sc", "dev/alfa", "dev/beta"] {
        fs::create_dir_all(home.join(dir)).unwrap();
    }
    home
}

#[test]
fn new_leader_with_mouse_only() {
    let home = fake_home();
    let mut ui = Ui::empty(&home);
    ui.app.close_popup();
    ui.shows("None yet.");
    ui.click("[NEW]");
    ui.shows("Check at least one project");
    ui.click(") sc");
    for name in ["alfa", "beta"] {
        ui.click("[ADD]");
        ui.shows("Add project");
        if name == "alfa" {
            ui.click("dev/");
        }
        ui.click(&format!("{name}/"));
        ui.click(&format!("[TAB PICK {name}"));
        ui.shows(&format!("[x] ~/dev/{name}"));
    }
    // Alfa may use job and sc. Beta has no account, so it is refused.
    ui.shows("[x] ~/dev/alfa");
    ui.click_in("~/dev/alfa", "[ ]");
    ui.click_in("~/dev/beta", "[x]  [DEL]");
    ui.click("[NEW]");
    ui.shows("Pick a worker account for ~/dev/beta");
    ui.click("[x] ~/dev/beta");
    ui.click("[+]");
    ui.click("[NEW]");
    ui.shows("leaders/alfa");
    let screen = ui.screen().replace(['"', '\n', ' ', '│'], "");
    assert!(
        screen.contains("dev/alfa") && !screen.contains("dev/beta"),
        "{screen}"
    );
    ui.shows("alfa sc");

    // The choices are remembered, and the second leader gets its own folder.
    ui.click("F5");
    ui.shows("[ ] ~/dev/beta");
    ui.shows("Name  alfa");
    ui.click("[DEL]");
    ui.click("[ ] ~/dev/beta");
    ui.click_in("~/dev/beta", "[ ]  [DEL]");
    ui.shows("Name  beta");
    ui.click("Name  beta");
    ui.app.handle(Event::Paste("new task".into()));
    ui.click("[NEW]");
    ui.shows("new-task sc");
    ui.click("LEADER]");
    ui.shows("leaders/alfa");

    let saved = fs::read_to_string(home.join(".mandor/config.json")).unwrap();
    let saved: serde_json::Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved["leaders"][0]["max_workers"], 6);
    let accounts = &saved["leaders"][0]["projects"][0]["worker_accounts"];
    assert_eq!(*accounts, serde_json::json!(["sc", "job"]));
    assert_eq!(saved["leaders"][0]["projects"].as_array().unwrap().len(), 1);
    assert_eq!(saved["leaders"][1]["name"], "new-task");
    assert_eq!(saved["choices"]["projects"].as_array().unwrap().len(), 1);
}

#[test]
fn new_leader_with_keyboard() {
    let home = fake_home();
    let mut ui = Ui::empty(&home);
    let press = |ui: &mut Ui, code: KeyCode| {
        ui.app.handle(Event::Key(code.into()));
        ui.screen();
    };
    ui.app.run(Action::New);
    ui.shows("New leader");
    // The focus starts on adding a folder. Search, enter it, then choose it.
    press(&mut ui, KeyCode::Enter);
    for name in ["dev", "alfa"] {
        name.chars().for_each(|c| press(&mut ui, KeyCode::Char(c)));
        press(&mut ui, KeyCode::Enter);
    }
    press(&mut ui, KeyCode::Tab);
    ui.shows("[x] ~/dev/alfa");
    press(&mut ui, KeyCode::Enter);
    ui.shows("alfa job");
}

#[test]
fn failed_leader_leaves_no_trace() {
    let home = fake_home();
    let mut ui = Ui::empty(&home);
    let store = Store::load(&home, &home.join(".mandor")).unwrap();
    let fail =
        |_: &Spec, _: Size| -> anyhow::Result<Session> { anyhow::bail!("claude is missing") };
    ui.app = App::new(store, Box::new(fail), Rect::new(0, 0, 100, 20));
    ui.app.run(Action::New);
    ui.click("[ADD]");
    ui.click("dev/");
    ui.click("[TAB PICK dev");
    ui.click("[NEW]");
    ui.shows("claude is missing");
    assert!(!home.join(".mandor/leaders/dev").exists());
    // Its choices are still remembered.
    let saved = fs::read_to_string(home.join(".mandor/config.json")).unwrap();
    assert!(
        saved.contains("\"leaders\": []") && saved.contains("/dev"),
        "{saved}"
    );
}

#[test]
fn same_name_gets_a_number() {
    let home = fake_home();
    let mut store = Store::load(&home, &home.join(".mandor")).unwrap();
    let choices = crate::store::Choices {
        leader_account: "job".into(),
        ..Default::default()
    };
    let mut names = Vec::new();
    for name in ["alfa", "alfa", "../alfa"] {
        names.push(store.new_leader(name, choices.clone()).unwrap().name);
    }
    assert_eq!(names, ["alfa job", "alfa-2 job", "alfa-3 job"]);
    assert!(store.new_leader("..", choices).is_err());
}

/// A new computer has no account yet. Everything can be set up from the terminal.
#[test]
fn terminal_opens_without_an_account() {
    let home = temp_dir();
    let mut ui = Ui::empty(&home);
    ui.app.close_popup();
    ui.shows("None yet. In a terminal:");
    ui.click("[NEW]");
    ui.shows("No accounts yet.");
    ui.click_in("[NEW]", "[TERMINAL]");
    ui.shows("●  terminal");
    std::fs::create_dir_all(home.join(".claude-job")).unwrap();
    ui.click("NEW]");
    ui.shows("(•) job");
    ui.click_in("[CANCEL]", "[TERMINAL]");
    ui.shows("●  terminal 2");
}
