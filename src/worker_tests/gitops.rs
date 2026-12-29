//! Tests the right-click menus and git buttons on screen.

use std::fs;

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use super::{approve, git, propose, setup};
use crate::ui_tests::Ui;

fn right_click(ui: &mut Ui, text: &str) {
    ui.shows(text);
    let screen = ui.screen();
    let mut lines = screen.lines().enumerate();
    let (y, line) = lines.find(|(_, l)| l.contains(text)).unwrap();
    let x = line[..line.find(text).unwrap()].chars().count() - 1;
    ui.app.handle(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Right),
        column: x as u16,
        row: y as u16,
        modifiers: KeyModifiers::NONE,
    }));
}

#[test]
fn commits_and_discards_from_the_git_tab() {
    let (mut ui, home) = setup();
    let project = home.join("shop");
    git(&project, &["config", "user.name", "test"]);
    git(&project, &["config", "user.email", "test@example.invalid"]);
    fs::write(project.join("a.txt"), "a\n").unwrap();
    fs::write(project.join("b.txt"), "b\n").unwrap();
    ui.click("RIGHT]");
    ui.click("[GIT]");
    ui.shows("[PULL] [PUSH] [FETCH]");
    ui.click("[COMMIT]");
    ui.shows("check the files to commit first");
    ui.click("[ESC CLOSE]");
    ui.click_in("a.txt", "[ ]");
    ui.shows("[x] ? a.txt");
    ui.click("[COMMIT]");
    ui.shows("Commit 1 file");
    ui.app.handle(Event::Paste("add a".into()));
    ui.click("[^S COMMIT]");
    ui.shows("add a");
    ui.shows("1 file +1 -0");
    ui.hides("a.txt");

    right_click(&mut ui, "b.txt");
    ui.click("DISCARD...");
    ui.shows("Discard changes in 1 file?");
    assert!(project.join("b.txt").exists());
    ui.click("[Y DISCARD]");
    ui.shows("No changes.");
    assert!(!project.join("b.txt").exists());
    // Push without a remote: the message comes from git, and nothing hangs.
    ui.click("[PUSH]");
    ui.shows("New branch on origin.");
    ui.click("[Y PUSH]");
    ui.shows("Failed");
    ui.click("[ESC CLOSE]");
    ui.shows("[PULL] [PUSH] [FETCH]");
}

#[test]
fn right_click_works_on_commits() {
    let (mut ui, home) = setup();
    let project = home.join("shop");
    git(&project, &["commit", "-q", "--allow-empty", "-m", "second"]);
    propose(&mut ui, "one");
    approve(&mut ui);
    ui.shows("●  one job");
    ui.click("●  alfa");
    ui.click("[+]");
    ui.click("[GIT TREE]");
    right_click(&mut ui, "first");
    ui.shows("RESET HARD");
    ui.click("CREATE BRANCH...");
    ui.app.handle(Event::Paste("feature".into()));
    ui.app.handle(Event::Key(KeyCode::Enter.into()));
    ui.shows("Created branch feature.");
    ui.shows("(feature)");
    right_click(&mut ui, "first");
    ui.click("SWITCH feature");
    ui.shows("HEAD -> feature");
    // Without a right click: the button for the selected commit.
    ui.click("MENU]");
    ui.shows("PUSH feature");
    ui.app.handle(Event::Key(KeyCode::Esc.into()));
    right_click(&mut ui, "second");
    ui.click("RESET SOFT");
    ui.shows("not part of feature");
    ui.click("[ESC CANCEL]");

    // Worker: only looking, because its changes go through the Inbox.
    ui.click("●  one");
    ui.click("[+]");
    ui.click("[GIT TREE]");
    right_click(&mut ui, "first");
    ui.shows("COPY SHA");
    ui.hides("RESET");
    ui.hides("CREATE");
}
