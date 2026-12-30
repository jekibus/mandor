//! Tests the terminal and git tree tabs.

use std::fs;

use crossterm::event::{Event, KeyCode};

use super::{approve, git, propose, setup};
use crate::ui_tests::Ui;

fn run(ui: &mut Ui, command: &str) {
    ui.app.handle(Event::Paste(command.into()));
    ui.app.handle(Event::Key(KeyCode::Enter.into()));
}

#[test]
fn terminal_runs_in_the_session_folder() {
    let (mut ui, home) = setup();
    propose(&mut ui, "one");
    approve(&mut ui);
    ui.shows("●  one job");
    ui.click("●  alfa");
    ui.click("[+]");
    ui.click("[TERMINAL]");
    ui.shows("[TERM 1 x]");
    ui.shows("[MANDOR]");
    // Typing goes straight to the terminal, without the leader's command path.
    run(
        &mut ui,
        "touch from-term; echo \"present${MANDOR_SOCKET}-$((40+2))\"",
    );
    ui.shows("present-42");
    assert!(home.join("shop/from-term").exists());
    fs::remove_file(home.join("shop/from-term")).unwrap();

    // A second terminal in the same row, then back to Claude.
    ui.click_in("[TERM 1", "[+]");
    ui.click("[TERMINAL]");
    ui.shows("[TERM 1 x]─[TERM 2 x]");
    ui.click("❯");
    ui.app.handle(Event::Paste("for-claude".into()));
    ui.shows("❯\u{a0}");
    ui.shows("for-claude");

    ui.click("●  one");
    ui.hides("[TERM 1 x]");
    ui.click("[+]");
    ui.click("[TERMINAL]");
    run(&mut ui, "touch owned-by-worker; echo done-$((1+1))");
    ui.shows("done-2");
    let tree = home.join(".mandor/worktrees/shop/one");
    assert!(tree.join("owned-by-worker").exists());
}

#[test]
fn closing_asks_only_when_something_runs() {
    let (mut ui, _) = setup();
    ui.click("[+]");
    ui.click("[TERMINAL]");
    ui.shows("[TERM 1 x]");
    run(&mut ui, "echo ready-$((1+1))");
    ui.shows("ready-2");
    ui.click("x]");
    ui.hides("[TERM 1");
    ui.hides("[UNSPLIT]");

    ui.click("[+]");
    ui.click("[TERMINAL]");
    run(&mut ui, "echo start-$((1+1)); sleep 60");
    ui.shows("start-2");
    ui.click("x]");
    ui.shows("Close this terminal?");
    ui.click("[ESC");
    ui.shows("[TERM 1 x]");
    ui.click("QUIT]");
    ui.shows("Open terminals: 1.");
    ui.click("[ESC");
    ui.click("x]");
    ui.click("[Y CLOSE]");
    ui.hides("[TERM 1");

    // Closing it with a command also closes its tab.
    ui.click("[+]");
    ui.click("[TERMINAL]");
    run(&mut ui, "exit");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while ui.screen().contains("[TERM 1") {
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn git_tree_opens_commits() {
    let (mut ui, home) = setup();
    let project = home.join("shop");
    for name in ["one", "two"] {
        fs::write(project.join(name), format!("text-{name}\n")).unwrap();
        git(&project, &["add", "."]);
        git(&project, &["commit", "-qm", &format!("add {name}")]);
    }
    ui.click("[+]");
    ui.click("[GIT TREE]");
    ui.shows("[GIT TREE x]");
    ui.shows("[MANDOR]");
    ui.shows("add two");
    ui.click("add one");
    ui.shows("[COMMIT ");
    ui.shows("   add one");
    ui.app.handle(Event::Key(KeyCode::End.into()));
    ui.shows("+text-one");
    ui.hides("text-two");
    // The next commit uses the same tab.
    ui.click("[GIT TREE");
    ui.app.handle(Event::Key(KeyCode::Up.into()));
    ui.app.handle(Event::Key(KeyCode::Enter.into()));
    ui.shows("   add two");
    ui.app.handle(Event::Key(KeyCode::End.into()));
    ui.shows("+text-two");
    let screen = ui.screen();
    assert_eq!(screen.matches("[COMMIT ").count(), 1);
    // A git tree that is already open is not opened twice.
    ui.click_in("[GIT TREE x]", "[+]");
    ui.click("[GIT TREE]");
    ui.shows("add one");
    assert_eq!(ui.screen().matches("[GIT TREE x]").count(), 1);
    // New commits appear by themselves.
    git(&project, &["commit", "-q", "--allow-empty", "-m", "newest"]);
    ui.shows("newest");
    ui.app.handle(Event::Key(KeyCode::Esc.into()));
    ui.hides("[GIT TREE x]");
}
