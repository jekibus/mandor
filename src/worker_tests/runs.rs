//! Tests the approved commands of a project, from the proposal to the RUN buttons.

use std::fs;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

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
        // Empty for a moment while it is written again.
        text.trim().parse().unwrap_or(0)
    };
    let alive = |pid: i32| unsafe { libc::kill(pid, 0) } == 0;
    let first = pid();
    assert!(alive(first));

    let args = ["run", "restart", "dev", "--project", "shop"];
    assert!(ask(&mut ui, &args).ok);
    wait("restarted", || ![0, first].contains(&pid()));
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

#[test]
fn closing_the_leader_stops_its_commands() {
    let (mut ui, home) = setup();
    let command = "sleep 300 & echo $! > .env.pid; echo ready; wait";
    set(&mut ui, "dev", command, &["--service"]);
    approve(&mut ui);
    news(&mut ui);
    assert!(run(&mut ui, "start", "dev").ok);
    wait("ready", || {
        run(&mut ui, "log", "dev").text.contains("ready")
    });
    let pid = fs::read_to_string(home.join("shop/.env.pid")).unwrap();
    let pid: i32 = pid.trim().parse().unwrap();
    let alive = || unsafe { libc::kill(pid, 0) } == 0;
    // Claude had a problem and comes right back, so it keeps running.
    let interrupt = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    ui.app.handle(Event::Key(interrupt));
    ui.click_when("[ENTER REOPEN");
    ui.shows("●  alfa job");
    assert!(list(&mut ui).contains("[running]") && alive());
    // A terminal of the user is not part of it.
    ui.click("[+]");
    ui.click("[TERMINAL]");
    ui.shows("[TERM 1 x]");
    ui.click_below("●  alfa", "[CLOSE]");
    ui.shows("Its commands that stop too: dev.");
    ui.shows("Its terminals that keep running: 1.");
    assert!(alive());
    ui.click("[Y CLOSE]");
    ui.shows("○  alfa");
    wait("its child stopped too", || {
        ui.screen();
        !alive()
    });
    ui.click("○  alfa");
    ui.shows("●  alfa job");
    ui.shows("[TERM 1 x]");
    assert!(!list(&mut ui).contains("[running]"));
}

#[test]
fn running_commands_come_first() {
    let (mut ui, _) = setup();
    for i in 1..8 {
        set(&mut ui, &format!("job{i}"), "sleep 300", &["--service"]);
        approve(&mut ui);
        news(&mut ui);
    }
    ui.size(150, 50);
    ui.click_when("[DETAILS]");
    ui.shows("RUN 6 of 7");
    ui.hides("job7");
    ui.click_in("RUN 6 of 7", "[MORE]");
    ui.shows("○ job7");
    let row = |ui: &mut Ui, text: &str| ui.screen().lines().position(|l| l.contains(text));
    let first = row(&mut ui, "○ job1");
    let (seven, six) = (row(&mut ui, "○ job7"), row(&mut ui, "○ job6"));
    ui.click_in("○ job7", "[START]");
    wait("on top", || row(&mut ui, "● job7   ") == first);
    // Another command is now where the user clicked, and a second click does not start it.
    assert_eq!(row(&mut ui, "○ job6"), seven);
    ui.click_in("○ job6", "[START]");
    ui.shows("○ job6");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    ui.shows("○ job6");
    ui.click("[LESS]");
    ui.shows("● job7   ");
    ui.hides("job6");
    ui.click_in("● job7   ", "[STOP]");
    wait("back in its order", || row(&mut ui, "○ job6") == six);
    ui.hides("○ job7   ");
}

#[test]
fn removes_a_command_with_a_button() {
    let (mut ui, _) = setup();
    let long = "install-the-report-dev";
    set(&mut ui, "report", "echo made-it", &[]);
    approve(&mut ui);
    set(&mut ui, long, "sleep 300", &["--service"]);
    approve(&mut ui);
    ui.size(150, 50);
    ui.click_when("[DETAILS]");
    // It ends by itself, so it is not something that stays on.
    ui.click_in("○ report", "[RUN]");
    ui.shows("✓ report");
    // A long name is not cut, and its buttons are below it.
    ui.shows(&format!("○ {long}"));
    ui.click_below(long, "[START]");
    ui.shows(&format!("● {long}"));
    std::thread::sleep(std::time::Duration::from_millis(1100));

    ui.click_in("✓ report", "[DEL]");
    ui.shows("Remove command report?");
    ui.shows("echo made-it");
    ui.click("[ESC CANCEL]");
    assert!(list(&mut ui).contains("report ["));
    ui.click_in("✓ report", "[DEL]");
    ui.click("[Y DEL]");
    assert!(!list(&mut ui).contains("report ["));
    // One that runs is stopped first.
    ui.hides("[DEL]");
    // The lines just moved, and clicks are ignored for a second.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    ui.click_below(long, "[STOP]");
    ui.shows("[START] [DEL]");
}
