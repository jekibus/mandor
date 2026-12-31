//! Tests editing files and unsaved text.

use std::fs;
use std::path::Path;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use super::{approve, propose, setup};
use crate::ui_tests::Ui;

fn write(ui: &mut Ui, text: &str) {
    for c in text.chars() {
        ui.app.handle(Event::Key(KeyCode::Char(c).into()));
    }
}

fn ctrl(ui: &mut Ui, c: char) {
    let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    ui.app.handle(Event::Key(key));
}

fn new_file(ui: &mut Ui) {
    ui.click("[+]");
    ui.click("[NEW FILE]");
}

/// Mandor is closed and reopened, and its leader is resumed.
fn restart(mut ui: Ui, home: &Path) -> Ui {
    ui.app.flush();
    drop(ui);
    let mut ui = Ui::empty(home);
    ui.app.close_popup();
    ui.click("○  alfa");
    ui.shows("●  alfa job");
    ui
}

fn drafts(home: &Path) -> usize {
    fs::read_dir(home.join(".mandor/drafts")).map_or(0, |all| all.count())
}

#[test]
fn notes_survive_until_saved() {
    let (mut ui, home) = setup();
    new_file(&mut ui);
    ui.shows("[untitled-1 x]");
    write(&mut ui, "meeting notes");
    ui.shows("[● untitled-1 x]");
    ui.shows("[^S SAVE]");
    ui.click("QUIT]");
    ui.shows("Unsaved files: 1, kept");

    let mut ui = restart(ui, &home);
    ui.shows("[● untitled-1 x]");
    ui.shows("1  meeting notes");
    // Typing still goes to Claude until the file is clicked.
    ui.click("1  meeting");
    ctrl(&mut ui, 's');
    ui.shows("Save untitled-1 as");
    ui.app.handle(Event::Key(KeyCode::Enter.into()));
    ui.shows("type a file name");
    write(&mut ui, "docs/meeting.md");
    ui.click("[ENTER SAVE]");
    ui.shows("[meeting.md x]");
    let saved = home.join("shop/docs/meeting.md");
    assert_eq!(fs::read_to_string(saved).unwrap(), "meeting notes");
    ui.app.flush();
    assert_eq!(drafts(&home), 0);
}

#[test]
fn edits_and_saves_a_project_file() {
    let (mut ui, home) = setup();
    let file = home.join("shop/a.txt");
    fs::write(&file, "one\ntwo\n").unwrap();
    ui.click("RIGHT]");
    ui.click_when("a.txt");
    ui.click_when("1  one");
    write(&mut ui, "x");
    ui.shows("[● a.txt x]");
    ctrl(&mut ui, 'z');
    ui.shows("[a.txt x]");
    ui.app.handle(Event::Paste("zero\rnew".into()));
    ui.shows("[● a.txt x]");
    ui.click("[^S SAVE]");
    ui.shows("[a.txt x]");
    let text = fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("zero\nnew") && text.ends_with("\ntwo\n"),
        "{text}"
    );

    // Not edited by the user yet: new content from Claude is shown right away.
    fs::write(&file, "from claude\n").unwrap();
    ui.shows("1  from claude");
    ui.click("1  from");
    write(&mut ui, "y");
    ui.click_in("● a.txt", "x]");
    ui.shows("Save a.txt?");
    ui.click("[ESC CANCEL]");
    ui.shows("[● a.txt x]");
    ui.click_in("● a.txt", "x]");
    ui.click("[D DISCARD]");
    ui.hides("a.txt x]");
    assert_eq!(fs::read_to_string(&file).unwrap(), "from claude\n");
}

#[test]
fn never_saves_over_changes_from_claude() {
    let (mut ui, home) = setup();
    let file = home.join("shop/a.txt");
    fs::write(&file, "one\n").unwrap();
    ui.click("RIGHT]");
    ui.click_when("a.txt");
    ui.click_when("1  one");
    write(&mut ui, "x");
    fs::write(&file, "from claude\n").unwrap();
    ctrl(&mut ui, 's');
    ui.shows("a.txt was changed on disk");
    ui.click("[ESC CANCEL]");
    ui.shows("[● a.txt x]");
    ui.shows(" a.txt changed");
    assert_eq!(fs::read_to_string(&file).unwrap(), "from claude\n");

    ctrl(&mut ui, 's');
    ui.click("[R RELOAD]");
    ui.shows("1  from claude");
    ui.shows("[a.txt x]");

    write(&mut ui, "z");
    fs::write(&file, "again\n").unwrap();
    ctrl(&mut ui, 's');
    ui.click("[O OVERWRITE]");
    ui.shows("[a.txt x]");
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains('z') && text.contains("claude"), "{text}");

    // Deleted by Claude: the text is still there, and can be saved again.
    write(&mut ui, "w");
    fs::remove_file(&file).unwrap();
    ctrl(&mut ui, 's');
    ui.click("[R RELOAD]");
    ui.shows("no longer exists");
    ui.click("[ESC CLOSE]");
    ui.shows("[● a.txt x]");
    ctrl(&mut ui, 's');
    ui.click("[O OVERWRITE]");
    assert!(fs::read_to_string(&file).unwrap().contains('w'));
}

#[test]
fn deleting_a_session_deletes_its_unsaved_files() {
    let (mut ui, home) = setup();
    new_file(&mut ui);
    write(&mut ui, "owned-by leader");
    propose(&mut ui, "one");
    approve(&mut ui);
    ui.shows("●  one job");
    ui.click("●  one");
    new_file(&mut ui);
    write(&mut ui, "owned-by worker");
    ui.app.flush();
    assert_eq!(drafts(&home), 2);

    ui.app.handle(Event::Key(KeyCode::F(7).into()));
    ui.click_when("[DEL]");
    ui.shows("Unsaved files that will be LOST: 1.");
    ui.click("[Y DEL]");
    ui.shows("No workers");
    assert_eq!(drafts(&home), 1);

    drop(ui);
    let mut ui = Ui::empty(&home);
    ui.app.close_popup();
    ui.click_below("○  alfa", "[DEL]");
    ui.shows("Unsaved files that will be LOST: 1.");
    ui.click("[Y DEL]");
    ui.hides("○  alfa");
    assert_eq!(drafts(&home), 0);
}
