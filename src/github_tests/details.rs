//! Tests the DETAILS tab of a worker and its leader.

use std::fs;

use super::{ask, setup};
use crate::ui_tests::Ui;
use crate::worker::git;

/// Worker "one" on branch feat/20 of "shop", for issue 12.
fn with_worker() -> (Ui, String, std::path::PathBuf) {
    let (mut ui, home) = setup();
    ui.tall(50);
    let shop = home.join("shop");
    let run = |args: &[&str]| {
        let user = [
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
        ];
        git(&shop, &[&user[..], args].concat()).unwrap();
    };
    git(&home, &["init", "-q", "--bare", "-b", "dev", "remote.git"]).unwrap();
    run(&["init", "-q", "-b", "dev"]);
    run(&["commit", "-q", "--allow-empty", "-m", "first"]);
    run(&[
        "remote",
        "add",
        "origin",
        home.join("remote.git").to_str().unwrap(),
    ]);
    run(&["push", "-q", "origin", "dev"]);
    let new = "worker new --project shop --name one --branch feat/20 --issue 12,99 --task x";
    let new: Vec<_> = new.split(' ').collect();
    let reply = ask(&mut ui, &new);
    assert!(reply.ok, "{}", reply.text);
    // A leader sees what waits for its workers.
    ui.click("[DETAILS]");
    ui.shows("new worker one");
    ui.click("[OPEN]");
    ui.click_when("[Y ");
    ui.shows("●  one job");
    ui.hides("WAITING FOR YOU");
    let file = fs::read(home.join(".mandor/config.json")).unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&file).unwrap();
    let get = |name: &str| saved["workers"][0][name].as_str().unwrap().to_string();
    (ui, get("session_id"), get("worktree").into())
}

#[test]
fn shows_what_a_worker_does() {
    let (mut ui, id, worktree) = with_worker();
    ui.click("●  one");
    ui.shows("#12 Importing customer");
    ui.shows("  WIP");
    ui.shows("#99 not in the open list");
    ui.shows("feat/20 from dev");
    ui.shows("0 commits · 0 files changed");
    ui.shows("#20 Fix import");
    ui.shows("CI passed · approved");
    ui.shows("job  no data yet");
    ui.hides("LAST REPORT");

    fs::write(worktree.join("a"), "x\n").unwrap();
    ui.shows("0 commits · 1 file changed");
    let report = format!("## Done\n**all** {}\nlast line", "word ".repeat(800));
    ask(&mut ui, &["hook", &id, "Stop", &report]);
    ui.shows("LAST REPORT");
    ui.shows("│ all word word");
    ui.hides("last line");
    // The account and the folder stay visible below a long report.
    ui.shows("FOLDER");
    ui.click("[MORE]");
    ui.shows("Last report: one job");
    ui.click("[ESC CLOSE]");
    ui.hides("Last report: one job");
    // Working on the next message does not remove it.
    ask(&mut ui, &["hook", &id, "UserPromptSubmit", ""]);
    ui.shows("LAST REPORT");
}

#[test]
fn shows_the_workers_of_a_leader() {
    let (mut ui, _, _) = with_worker();
    ui.shows("WORKERS 1 open, at most 2");
    ui.shows("PROJECTS");
    ui.shows("│ depot");
    ui.click("● one ");
    ui.shows("feat/20 from dev");
    // Too short for everything, so it scrolls.
    ui.tall(14);
    ui.hides("FOLDER");
    for _ in 0..40 {
        ui.scroll_down(95, 8);
    }
    ui.shows("FOLDER");
}

#[test]
fn commands_are_grouped_by_project() {
    let (mut ui, _) = setup();
    ui.tall(60);
    let set = |ui: &mut Ui, name: &str, project: &str| {
        let args = ["run", "set", name, "--project", project];
        let args = [&args[..], &["--command", "sleep 300"]].concat();
        assert!(ask(ui, &args).ok);
        ui.click("INBOX]");
        ui.click("[Y APPROVE]");
    };
    for i in 1..6 {
        set(&mut ui, &format!("shop{i}"), "shop");
    }
    for i in 1..4 {
        set(&mut ui, &format!("depot{i}"), "depot");
    }
    ui.click("[DETAILS]");
    let order = |ui: &mut Ui, all: &[&str]| {
        let screen = ui.screen();
        let screen = &screen[screen.find("RUN 6 of 8").unwrap()..];
        let found: Vec<_> = all.iter().map(|text| screen.find(text).unwrap()).collect();
        assert!(found.is_sorted(), "{all:?}\n{screen}");
    };
    ui.shows("RUN 6 of 8");
    let first = ["│ shop ", "○ shop1", "○ shop5", "│ depot ", "○ depot1"];
    order(&mut ui, &first);
    ui.hides("depot2");
    // One that runs comes first with its project, and is never behind [MORE].
    let args = ["run", "start", "depot3", "--project", "depot"];
    assert!(ask(&mut ui, &args).ok);
    ui.shows("● depot3   ");
    let running = ["│ depot ", "● depot3", "○ depot1", "│ shop ", "○ shop1"];
    order(&mut ui, &running);
}
