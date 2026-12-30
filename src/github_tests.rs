//! Tests the right column: pick an issue or PR, ask the leader to work on it, and merge.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use crossterm::event::{Event, KeyCode};

use crate::github::{Check, Item, Kind, Source, Tone};
use crate::session::{Input, Session, Size};
use crate::store::{Choices, Project, Store};
use crate::tests::{sh_spec, temp_dir, wait};
use crate::ui_tests::Ui;

fn list(project: &Path, kind: Kind) -> Result<Vec<Item>> {
    let item = |number, title: &str| Item {
        number,
        title: title.into(),
        status: None,
    };
    let pr = |number, title| Item {
        status: Some(("CI passed · approved".into(), Tone::Good)),
        ..item(number, title)
    };
    Ok(match (project.ends_with("shop"), kind) {
        (true, Kind::Issues) => vec![
            Item {
                status: Some(("WIP".into(), Tone::Wait)),
                ..item(12, "Importing customer data fails in the report")
            },
            item(7, "Colour"),
        ],
        (true, Kind::Prs) => vec![pr(20, "Fix import"), pr(21, "Broken")],
        (false, _) => vec![item(3, "Depot issue")],
    })
}

/// PR 20 is healthy, PR 21 is refused.
fn check(_: &Path, number: u64) -> Result<Check> {
    if number == 21 {
        bail!("CI failed.");
    }
    Ok(Check {
        number,
        base: "dev".into(),
        head: "abc".into(),
        text: vec!["Fix import".into(), "!! Merging may start a deploy.".into()],
    })
}

/// Record merges in the project folder, not on GitHub.
fn merge(project: &Path, check: &Check) -> Result<()> {
    let text = format!("{} {}", check.number, check.head);
    Ok(fs::write(project.join("merge"), text)?)
}

/// Leader "alfa" with the projects "shop" and "depot", and the right column open.
fn setup() -> (Ui, PathBuf) {
    let home = temp_dir();
    fs::create_dir_all(home.join(".claude-job")).unwrap();
    let project = |name: &str| {
        fs::create_dir_all(home.join(name)).unwrap();
        Project {
            path: home.join(name),
            enabled: true,
            worker_accounts: vec!["job".into()],
        }
    };
    let choices = Choices {
        leader_account: "job".into(),
        projects: vec![project("shop"), project("depot")],
        max_workers: 2,
    };
    let mut store = Store::load(&home, &home.join(".mandor")).unwrap();
    store.new_leader("alfa", choices).unwrap();
    let mut ui = Ui::empty(&home);
    ui.app.github.source = Source {
        list,
        check,
        merge,
        ..Source::default()
    };
    ui.app.close_popup();
    ui.click("○  alfa");
    ui.click("RIGHT]");
    ui.click("[GITHUB]");
    ui.shows("[ISSUES 2] [PRS]");
    (ui, home)
}

#[test]
fn picks_issues_and_asks_leader_for_plan() {
    let (mut ui, _) = setup();
    ui.shows("updated just now");
    ui.shows("    WIP");
    ui.click("[PLAN]");
    ui.shows("Check at least one item");
    ui.click("[ESC CLOSE]");

    ui.click("[ ] #12");
    ui.shows("[x] #12");
    // Through the search.
    ui.click("[FIND]");
    ui.click(" #7 Colour");
    ui.shows("[x] #7");
    ui.click("[PLAN 2]");
    // The text is cut by the terminal width.
    ui.shows(": #7, #12. Read");
    ui.shows("[ ] #12");

    ui.click("( ) depot");
    ui.shows("[ISSUES 1]");
    ui.shows("[ ] #3 Depot issue");
    ui.click("RIGHT]");
    ui.hides("GITHUB");
}

#[test]
fn limits_issues_and_filters_by_status() {
    let (mut ui, home) = setup();
    ui.app.github.source.list = |_, _| {
        let issue = |number| Item {
            number,
            title: format!("issue-{number}"),
            status: match number {
                2 => Some(("WIP".into(), Tone::Wait)),
                _ => Some(("Backlog".into(), Tone::Plain)),
            },
        };
        Ok((1..=25).rev().map(issue).collect())
    };
    ui.click("[REFRESH]");
    ui.shows("[ISSUES 25]");
    ui.shows("[STATUS: ALL]");
    ui.click("[MORE 5]");
    ui.hides("[MORE");

    ui.click("[STATUS: ALL]");
    ui.shows("Backlog (24)");
    ui.click("WIP (1)");
    ui.shows("[STATUS: WIP]");
    ui.shows("[ ] #2 issue-2");
    ui.hides("#25");
    // Found issues are checked and shown, even with another status.
    ui.click("[FIND]");
    ui.click(" #25 issue-25");
    ui.shows("[x] #25");
    ui.shows("[PLAN 1]");
    let store = Store::load(&home, &home.join(".mandor")).unwrap();
    assert_eq!(store.status(&home.join("shop")).unwrap(), "WIP");

    ui.click("[STATUS: WIP]");
    ui.click("ALL (25)");
    ui.shows("[STATUS: ALL]");
    let store = Store::load(&home, &home.join(".mandor")).unwrap();
    assert_eq!(store.status(&home.join("shop")), None);
}

#[test]
fn merges_only_after_user_confirms() {
    let (mut ui, home) = setup();
    let merged = home.join("shop/merge");
    ui.click("[PRS]");
    ui.shows("[ISSUES] [PRS 2]");
    ui.shows("CI passed · approved");
    ui.click("[MERGE]");
    ui.shows("Check exactly one PR");
    ui.click("[ESC CLOSE]");

    ui.click("[ ] #21");
    ui.click("[MERGE]");
    ui.shows("CI failed.");
    ui.hides("[Y MERGE]");
    ui.app.handle(Event::Key(KeyCode::Char('y').into()));
    ui.click("[ESC CLOSE]");
    ui.click("[x] #21");

    ui.click("[ ] #20");
    ui.click("[MERGE]");
    ui.shows("Merge #20 into dev?");
    ui.shows("may start a deploy");
    ui.click("[ESC CANCEL]");
    assert!(!merged.exists());
    ui.click("[MERGE]");
    ui.click_when("[Y MERGE]");
    ui.shows("PR #20 is merged into dev.");
    assert_eq!(fs::read_to_string(&merged).unwrap(), "20 abc");
    ui.click("[ESC CLOSE]");

    ui.click("[REVIEW]");
    ui.shows("Review these GitHub pull requests");
    ui.shows("[ ] #20");
}

#[test]
fn recognizes_claude_input_box() {
    let state = |text: &str| {
        let size = Size { rows: 10, cols: 40 };
        let spec = sh_spec(&format!("printf '{text}\\nmark'; cat"), vec![]);
        let s = Session::spawn(&spec, size, || {}).unwrap();
        wait("screen", || {
            let screen = s.screen();
            let mut cells = screen.term.renderable_content().display_iter;
            cells.any(|c| c.c == 'k')
        });
        let state = s.screen().input();
        s.stop();
        state
    };
    assert_eq!(
        state("❯ old\\n❯\u{a0}\\033[2mTry this\\033[0m"),
        Input::Empty
    );
    assert_eq!(state("❯\u{a0}typing"), Input::Draft);
    // A permission dialog.
    assert_eq!(state("❯\u{a0}\\n❯ 1. Yes"), Input::Hidden);
    assert_eq!(state("loading"), Input::Hidden);
}
