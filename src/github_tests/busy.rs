//! Tests the issues in progress above the status filter.

use super::{ask, setup};
use crate::github::{Item, Tone};
use crate::ui_tests::Ui;

/// Every issue up to 9. The ones up to 4 are WIP.
fn many(ui: &mut Ui) {
    ui.app.github.source.list = |_, _| {
        let issue = |number| Item {
            number,
            title: format!("issue-{number}"),
            status: Some(match number {
                0..=4 => ("WIP".into(), Tone::Wait),
                _ => ("Todo".into(), Tone::Plain),
            }),
            branch: None,
            who: Vec::new(),
        };
        Ok((1..=9).rev().map(issue).collect())
    };
    ui.click("[REFRESH]");
    ui.shows("[ISSUES 9]");
}

fn propose(ui: &mut Ui, issues: &str) {
    let args = ["worker", "new", "--project", "depot", "--name", "one"];
    let more = ["--issue", issues, "--issue-project", "shop", "--task", "x"];
    let reply = ask(ui, &[&args[..], &more].concat());
    assert!(reply.ok, "{}", reply.text);
}

/// The line number of the first line with this text.
fn line(ui: &mut Ui, text: &str) -> usize {
    let screen = ui.screen();
    let found = screen.lines().position(|l| l.contains(text));
    found.unwrap_or_else(|| panic!("{text} not shown:\n{screen}"))
}

#[test]
fn issues_in_progress_stay_above_the_filter() {
    let (mut ui, home) = setup();
    ui.tall(60);
    let depot = home.join("depot");
    crate::worker::git(&depot, &["init", "-q", "-b", "main"]).unwrap();
    let user = ["-c", "user.name=t", "-c", "user.email=t@example.invalid"];
    let first = ["commit", "-q", "--allow-empty", "-m", "first"];
    crate::worker::git(&depot, &[&user[..], &first].concat()).unwrap();
    many(&mut ui);
    ui.hides("IN PROGRESS");
    ui.click("[STATUS: ALL]");
    ui.click("Todo (5)");
    ui.hides("issue-4");

    propose(&mut ui, "1,2,3,4");
    ui.shows("IN PROGRESS 4 [MORE 1]");
    ui.shows("●  #4 issue-4");
    ui.shows("WIP · worker one");
    assert!(line(&mut ui, "issue-4") < line(&mut ui, "[STATUS: Todo]"));
    assert!(line(&mut ui, "[STATUS: Todo]") < line(&mut ui, "issue-9"));
    ui.hides("issue-1");
    ui.click("[MORE 1]");
    ui.shows("issue-1");
    ui.click("[LESS]");
    ui.hides("issue-1");

    // Not listed twice when the filter matches.
    ui.click("[STATUS: Todo]");
    ui.click("WIP (4)");
    ui.shows("No other issues.");
    assert_eq!(ui.screen().matches("issue-4").count(), 1);
    // On a short screen there is still room for the others.
    ui.click("[STATUS: WIP]");
    ui.click("ALL (9)");
    ui.tall(22);
    ui.shows("[MORE 2]");
    ui.shows("[ ] #9 issue-9");

    ui.click("●  #4");
    ui.shows("new worker");
    ui.click("[R ");
    ui.hides("IN PROGRESS");
    ui.tall(60);
    ui.shows("[ ] #4 issue-4");
}
