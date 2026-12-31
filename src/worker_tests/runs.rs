//! Tests the approved commands of a project, from the proposal to the RUN buttons.

use std::fs;

use super::{approve, ask, setup, wait};
use crate::store::Store;
use crate::ui_tests::Ui;

fn set(ui: &mut Ui, name: &str, command: &str, flags: &[&str]) -> crate::ipc::Reply {
    let start = [
        "run",
        "set",
        name,
        "--project",
        "shop",
        "--command",
        command,
    ];
    ask(ui, &[&start[..], flags].concat())
}

fn run(ui: &mut Ui, verb: &str, name: &str) -> crate::ipc::Reply {
    ask(ui, &["run", verb, name, "--project", "shop"])
}

fn list(ui: &mut Ui) -> String {
    ask(ui, &["run", "list", "--project", "shop"]).text
}

fn news(ui: &mut Ui) -> String {
    ask(ui, &["worker", "wait"]).text
}

#[test]
fn leader_runs_only_what_was_approved() {
    let (mut ui, home) = setup();
    assert!(!run(&mut ui, "start", "hello").ok, "not known");
    assert!(set(&mut ui, "hello", "pwd; echo out-$((40+2)); exit 3", &[]).ok);
    assert!(!run(&mut ui, "start", "hello").ok, "not approved yet");
    assert!(
        !set(&mut ui, "hello", "echo other", &[]).ok,
        "still waiting"
    );
    ui.click("INBOX]");
    ui.shows("add a command");
    ui.shows("exit 3");
    ui.shows("outside the sandbox");
    ui.click("[Y APPROVE]");
    assert!(news(&mut ui).contains("approved"));
    let project = home.join("shop");
    let store = Store::load(&home, &home.join(".mandor")).unwrap();
    assert_eq!(store.runs(&project).len(), 1);

    assert!(run(&mut ui, "start", "hello").ok);
    let text = news(&mut ui);
    assert!(text.contains("exit code 3") && text.contains("out-42"));
    assert!(text.contains("shop"), "in the project folder: {text}");
    assert!(run(&mut ui, "log", "hello").text.contains("out-42"));
    ui.shows("✕ hello");

    // Another command under the same name needs approval again, and until then the old one stays.
    assert!(set(&mut ui, "hello", "echo other", &[]).ok);
    ui.click("INBOX]");
    ui.shows("It replaces:");
    ui.click("[R REJECT]");
    assert!(list(&mut ui).contains("exit 3"));
    news(&mut ui);
    assert!(run(&mut ui, "off", "hello").ok);
    assert!(list(&mut ui).contains("exit 3"));
    approve(&mut ui);
    assert!(list(&mut ui).contains("No commands"));
}

#[test]
fn asks_every_time() {
    let (mut ui, home) = setup();
    let project = home.join("shop");
    set(&mut ui, "migrate", "echo x >> .env.ran", &["--ask"]);
    approve(&mut ui);
    news(&mut ui);
    for times in 1..3 {
        assert!(run(&mut ui, "start", "migrate").text.contains("waiting"));
        ui.click("INBOX]");
        ui.shows("run a command");
        ui.click("[Y APPROVE]");
        wait("it ran", || {
            ui.screen();
            fs::read_to_string(project.join(".env.ran")).is_ok_and(|t| t.lines().count() == times)
        });
        wait("ended", || {
            ui.screen();
            list(&mut ui).contains("[finished]")
        });
    }
}

#[test]
fn service_with_buttons() {
    let (mut ui, home) = setup();
    let project = home.join("shop");
    // A child in the background, as a dev server has.
    let command = "sleep 300 & echo $! > .env.pid; echo ready; wait";
    set(&mut ui, "dev", command, &["--service"]);
    approve(&mut ui);
    ui.size(150, 40);
    ui.click_when("[DETAILS]");
    ui.shows("○ dev");
    ui.click_in("○ dev", "[START]");
    ui.shows("[STOP]");
    ui.shows("[MANDOR]");
    wait("ready", || {
        run(&mut ui, "log", "dev").text.contains("ready")
    });
    assert!(!run(&mut ui, "start", "dev").ok, "already running");
    let pid = || -> i32 {
        let text = fs::read_to_string(project.join(".env.pid")).unwrap();
        text.trim().parse().unwrap()
    };
    let alive = |pid: i32| unsafe { libc::kill(pid, 0) } == 0;
    let first = pid();
    assert!(alive(first));

    let args = ["run", "restart", "dev", "--project", "shop"];
    assert!(ask(&mut ui, &args).ok);
    wait("restarted", || pid() != first);
    assert!(!alive(first), "its child stopped too");
    let second = pid();
    ui.click_in("● dev", "[STOP]");
    wait("stopped", || {
        ui.screen();
        !alive(second)
    });
    ui.shows("[START]");
    assert!(list(&mut ui).contains("[stopped]"));
    // The name opens its output.
    ui.click_in("[START]", "dev");
    ui.shows("ready");
}
