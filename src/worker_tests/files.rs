//! Tests the GIT and FILE tabs, and file contents below the terminal.

use std::fs;

use crossterm::event::{
    Event, KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

use super::{approve, git, propose, setup};
use crate::tests::wait;
use crate::ui_tests::Ui;

fn key(ui: &mut Ui, code: KeyCode) {
    ui.app.handle(Event::Key(code.into()));
}

#[test]
fn shows_project_files_for_leader() {
    let (mut ui, home) = setup();
    let project = home.join("shop");
    fs::create_dir_all(project.join("src")).unwrap();
    let long = format!("line-1\n{}\nline-last\n", "x\n".repeat(40));
    fs::write(project.join("src/a.txt"), long).unwrap();
    ui.click("RIGHT]");
    ui.shows("[FILE]─[GIT]─[GITHUB]─[DETAILS]");
    // The first tab opens right away.
    ui.shows("▸ src");
    ui.click("▸ src");
    ui.click("a.txt");
    ui.shows("1  line-1");
    // Claude stays visible above it.
    ui.shows("❯");

    // Typing still goes to Claude until the file panel is clicked.
    key(&mut ui, KeyCode::Char('d'));
    ui.shows("[DIFF]─[CLOSE]");
    ui.click("line-1");
    // Letters are now typing, so the buttons have no shortcuts.
    ui.app.handle(Event::Key(KeyEvent::new(
        KeyCode::End,
        KeyModifiers::CONTROL,
    )));
    ui.shows("line-last");
    ui.shows("[DIFF]─[CLOSE]");
    ui.click("[DIFF]");
    ui.shows("+line-1");
    ui.shows("[D FULL]");
    // Click the terminal: ESC belongs to Claude again.
    ui.click("❯");
    ui.shows("[FULL]");
    key(&mut ui, KeyCode::Esc);
    ui.shows("+line-1");
    ui.click("[CLOSE]");
    ui.hides("+line-1");
}

#[test]
fn follows_the_open_worker() {
    let (mut ui, home) = setup();
    propose(&mut ui, "one");
    approve(&mut ui);
    ui.shows("●  one job");
    let tree = home.join(".mandor/worktrees/shop/one");
    fs::write(tree.join("already.txt"), "a\nb\n").unwrap();
    git(&tree, &["add", "."]);
    git(&tree, &["commit", "-qm", "one"]);
    fs::write(tree.join("not-yet.txt"), "c\n").unwrap();

    ui.click("RIGHT]");
    ui.click("[GIT]");
    // Leader: the project folder has not changed.
    ui.shows("No changes.");
    ui.click("●  one");
    ui.shows("[FILE]─[GIT]─[GITHUB]─[DETAILS]");
    // What the worker already committed is visible too.
    ui.shows("2 files +3 -0");
    ui.click("? not-yet.txt");
    ui.shows("+c");
    ui.click("[NEXT]");
    ui.shows("+a");
    ui.click("PREV]");
    ui.shows("+c");
    // A worker's file is not shown over another session.
    ui.click("●  alfa");
    ui.hides("+c");
    ui.click("●  one");
    ui.shows("+c");
    // New changes appear by themselves.
    fs::write(tree.join("not-yet.txt"), "c\nd\n").unwrap();
    ui.shows("+d");
    ui.shows("2 files +4 -0");
}

#[test]
fn each_session_keeps_its_own_tabs() {
    let (mut ui, home) = setup();
    let project = home.join("shop");
    fs::write(project.join("a.txt"), "text-a\n").unwrap();
    fs::write(project.join("b.txt"), "text-b\n").unwrap();
    propose(&mut ui, "one");
    approve(&mut ui);
    ui.shows("●  one job");
    ui.click("●  one");
    ui.shows("[WORKER]");
    ui.hides("[MANDOR]");
    ui.click("●  alfa");
    ui.hides("[WORKER]");
    // At first only Claude, and the session list is not repeated in the tabs.
    ui.shows("[MANDOR]");
    ui.hides("[UNSPLIT]");
    ui.click("RIGHT]");
    ui.click("[FILE]");
    ui.click_when("a.txt");
    ui.shows("text-a");
    ui.shows("[MANDOR]");
    ui.click("b.txt");
    ui.shows("[a.txt x]─[b.txt x]");
    ui.hides("text-a");
    // A file that is already open is not opened twice.
    ui.click(" a.txt");
    ui.shows("text-a");
    ui.shows("[a.txt x]─[b.txt x]");

    ui.click("●  one");
    ui.hides("[a.txt x]");
    ui.click("●  alfa");
    ui.shows("[a.txt x]─[b.txt x]");

    // One row: Claude is covered, then shown again through its tab.
    ui.click("RIGHT]");
    ui.click("[UNSPLIT]");
    ui.shows("[MANDOR] [a.txt x] [b.txt x]");
    ui.click("[MANDOR]");
    ui.shows("❯");
    ui.click("[b.txt");
    ui.shows("text-b");
    ui.click("[SPLIT]");
    ui.shows("[MANDOR] [a.txt x]");
    ui.shows("text-b");
    ui.click("[UP]");
    ui.shows("[MANDOR] [a.txt x] [b.txt x]");
    ui.click_in("[MANDOR]", "x] [b.txt");
    ui.hides("[a.txt x]");
    ui.click("[MANDOR]");
    ui.shows("❯");
}

#[test]
fn divider_can_be_dragged() {
    let (mut ui, home) = setup();
    fs::write(home.join("shop/a.txt"), "text-a\n").unwrap();
    ui.click("RIGHT]");
    ui.click("[FILE]");
    ui.click_when("a.txt");
    ui.shows("text-a");
    let row = |ui: &mut Ui| {
        let screen = ui.screen();
        let row = screen.lines().position(|l| l.contains("[a.txt x]"));
        row.unwrap() as u16
    };
    let from = row(&mut ui);
    let mouse = |ui: &mut Ui, kind, y| {
        ui.app.handle(Event::Mouse(MouseEvent {
            kind,
            column: 45,
            row: y,
            modifiers: KeyModifiers::NONE,
        }));
    };
    mouse(&mut ui, MouseEventKind::Down(MouseButton::Left), from);
    mouse(&mut ui, MouseEventKind::Drag(MouseButton::Left), from - 4);
    assert_eq!(row(&mut ui), from - 4);
    mouse(&mut ui, MouseEventKind::Up(MouseButton::Left), from - 4);
    // After release, the divider no longer follows.
    mouse(&mut ui, MouseEventKind::Drag(MouseButton::Left), from);
    assert_eq!(row(&mut ui), from - 4);
}

#[test]
fn finds_files_by_name() {
    let (mut ui, home) = setup();
    let project = home.join("shop");
    fs::create_dir_all(project.join("src/inside")).unwrap();
    fs::write(project.join("src/inside/basket.js"), "text-basket\n").unwrap();
    fs::write(project.join("other.txt"), "text-other\n").unwrap();
    // The right column was never opened, so the search loads the list.
    ui.click("FIND]");
    ui.shows("Find a session, leader, file, or text");
    ui.shows("●  alfa job");
    ui.hides("file  other.txt");
    ui.app.handle(Event::Paste("bask".into()));
    // What is typed shows right away, the list follows.
    let screen = ui.screen();
    assert!(screen.contains("> bask") && screen.contains("│ ●  alfa job"));
    ui.shows("file  src/inside/basket.js");
    ui.hides("│ ●  alfa job");
    key(&mut ui, KeyCode::Enter);
    ui.hides("Find a session");
    ui.shows("text-basket");
    ui.shows("[MANDOR]");

    ui.click("RIGHT]");
    ui.shows("▸ src");
    ui.click_in("[REFRESH]", "[FIND]");
    ui.shows("Find a file");
    ui.click_when("file  other.txt");
    ui.shows("text-other");
    // Both stay open.
    ui.click("RIGHT]");
    ui.shows("[basket.js x]─[other.txt x]");
}

#[test]
fn finds_text_inside_files() {
    let (mut ui, home) = setup();
    let project = home.join("shop");
    let text = format!(
        "first\n{}  price - Discount\n{}",
        "x\n".repeat(60),
        "y\n".repeat(60)
    );
    fs::write(project.join("count.js"), text).unwrap();
    ui.click("FIND]");
    ui.app.handle(Event::Paste("di".into()));
    ui.shows("no matches");
    ui.app.handle(Event::Paste("scoun".into()));
    ui.shows("text  count.js:62  price - Discount");
    ui.click("text  count.js");
    ui.hides("Find a session");
    // Straight at the line, not at the start of the file.
    ui.shows("62    price - Discount");
    ui.hides("first");
    ui.click("62    price");
    ui.app.handle(Event::Key(KeyEvent::new(
        KeyCode::Home,
        KeyModifiers::CONTROL,
    )));
    ui.shows("first");
    ui.click("FIND]");
    ui.app.handle(Event::Paste("not-present".into()));
    ui.shows("no matches");
}

#[test]
fn images_open_in_their_own_app() {
    let (mut ui, home) = setup();
    let project = home.join("shop");
    // Record it instead of opening an app.
    ui.app.outside = Some(|file| {
        let clicks = file.with_extension("clicks");
        let before = fs::read_to_string(&clicks).unwrap_or_default();
        fs::write(clicks, before + "x")?;
        wait("allowed to open", || !file.with_extension("hold").exists());
        Ok(fs::write(file.with_extension("opened"), "")?)
    });
    for name in ["old.png", "logo.svg"] {
        fs::write(project.join(name), "text-image\n").unwrap();
    }
    git(&project, &["add", "."]);
    git(&project, &["commit", "-qm", "images"]);
    fs::write(project.join("photo.png"), [0, 1]).unwrap();
    fs::write(project.join("logo.svg"), "text-changed\n").unwrap();
    fs::remove_file(project.join("old.png")).unwrap();
    std::os::unix::fs::symlink("/etc/hosts", project.join("link.png")).unwrap();

    ui.click("RIGHT]");
    fs::write(project.join("photo.hold"), "").unwrap();
    ui.click_when("photo.png");
    // Until it is open: a sign, and another click does nothing.
    ui.shows("OPENING");
    ui.click("photo.png");
    ui.shows("OPENING");
    fs::remove_file(project.join("photo.hold")).unwrap();
    wait("photo", || {
        ui.screen();
        project.join("photo.opened").exists()
    });
    ui.hides("photo.png x]");
    wait("ready again", || !ui.screen().contains("OPENING"));
    assert_eq!(fs::read(project.join("photo.clicks")).unwrap(), b"x");
    ui.click("link.png");
    ui.shows("a link to outside the project");
    ui.click("[ESC CLOSE]");

    // Changes to an SVG are text, and a deleted image can only be shown as a diff.
    ui.click("[GIT]");
    ui.click_when("logo.svg");
    ui.shows("+text-changed");
    ui.click("old.png");
    ui.shows("[DIFF old.png x]");
    assert!(!project.join("logo.opened").exists());
}
