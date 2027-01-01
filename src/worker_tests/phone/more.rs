//! Plans, long tasks, commands, and the language of messages on the phone.

use super::*;
use crate::language::Language;

fn reply(telegram: &Telegram, message: i64, text: &str) {
    telegram.push(
        json!({"message": {"text": text, "from": {"id": ME}, "chat": {"id": CHAT},
        "reply_to_message": {"message_id": message}}}),
    );
}

#[test]
fn agrees_with_a_plan() {
    let (mut ui, _, telegram) = connected(true);
    ask(&mut ui, &["plan", "1. first idea\n```\nhidden\n```"]);
    // Changed in the same turn, after a question.
    ask(&mut ui, &["plan", "1. better idea\n```\nhidden\n```"]);
    ask(&mut ui, &["hook", "", "Stop", "The plan is ready."]);
    let message = telegram.got(&mut ui, "PLAN · alfa");
    assert!(message.1["text"].as_str().unwrap().contains("better idea"));
    telegram.press(ME, &message, "REVISE");
    telegram.got(&mut ui, "Reply to this message with what to change.");
    reply(&telegram, message.0, "smaller steps");
    let (id, body) = telegram.message(&mut ui, "Sent to Claude.");
    assert!(id == message.0 && !has_buttons(&body));
    ui.shows("On the plan: smaller steps");
    ask(&mut ui, &["hook", "", "UserPromptSubmit", ""]);

    ask(&mut ui, &["plan", "1. small step"]);
    ask(&mut ui, &["hook", "", "Stop", "Changed."]);
    let message = telegram.got(&mut ui, "1. small step");
    telegram.press(ME, &message, "START");
    telegram.message(&mut ui, "Started.");
    ui.shows("Start the plan");
    ask(&mut ui, &["hook", "", "UserPromptSubmit", ""]);
    // Not again when it finishes the work, and nothing of its code was sent.
    ask(&mut ui, &["hook", "", "Stop", "Done."]);
    telegram.got(&mut ui, "1 leader finished");
    let all = telegram.everything();
    assert!(!all.contains("hidden") && !all.contains("first idea"));
}

#[test]
fn answers_plan_mode() {
    let (mut ui, _, telegram) = connected(true);
    let input = json!({"plan": "1. do it", "planFilePath": "/p.md"}).to_string();
    let answer = send(&mut ui, &["ask", "", &input, "q1"]);
    let message = telegram.got(&mut ui, "1. do it");
    telegram.press(ME, &message, "START");
    telegram.message(&mut ui, "Started.");
    let got: Value = serde_json::from_str(&answer.recv().unwrap().text).unwrap();
    assert_eq!(got["plan"], "1. do it");
    let answer = send(&mut ui, &["ask", "", &input.replace("do", "try"), "q2"]);
    let message = telegram.got(&mut ui, "1. try it");
    reply(&telegram, message.0, "not yet");
    telegram.message(&mut ui, "Sent to Claude.");
    let got: Value = serde_json::from_str(&answer.recv().unwrap().text).unwrap();
    assert_eq!(got, json!({"deny": "not yet"}));
}

fn propose_task(ui: &mut Ui, name: &str, task: &str) {
    let args = [
        "worker",
        "new",
        "--project",
        "shop",
        "--name",
        name,
        "--issue",
        "none",
        "--task",
        task,
    ];
    let reply = ask(ui, &args);
    assert!(reply.ok, "{}", reply.text);
}

#[test]
fn sends_all_of_a_long_task() {
    let (mut ui, _, telegram) = connected(true);
    let line = "one more thing to do\n";
    propose_task(&mut ui, "long", &(line.repeat(300) + "the very end"));
    let last = telegram.got(&mut ui, "the very end");
    assert!(last.1["text"].as_str().unwrap().starts_with("(2/2)"));
    let first = telegram.got(&mut ui, "(1/2)");
    assert!(first.0 < last.0 && !has_buttons(&first.1) && has_buttons(&last.1));
    let all = telegram.everything();
    assert_eq!(all.matches("one more thing to do").count(), 300);

    propose_task(&mut ui, "huge", &line.repeat(1500));
    let message = telegram.got(&mut ui, "Too long for the phone.");
    let buttons = message.1["reply_markup"].to_string();
    assert!(!buttons.contains("APPROVE") && buttons.contains("REJECT"));
}

#[test]
fn approves_commands_only_if_allowed() {
    let (mut ui, home, telegram) = connected(true);
    ui.size(130, 44);
    ui.click("PHONE]");
    ui.click("[COMMANDS OFF]");
    ui.shows("[COMMANDS ON]");
    ui.click("[ESC CLOSE]");
    let set = |ui: &mut Ui, name: &str, ask_flag: &[&str]| {
        let mut args = vec!["run", "set", name, "--project", "shop", "--command"];
        args.push("echo test");
        args.extend(ask_flag);
        assert!(ask(ui, &args).ok);
    };
    let runs = |home: &std::path::Path| {
        let store = Store::load(home, &home.join(".mandor")).unwrap();
        store.runs(&home.join("shop")).to_vec()
    };
    set(&mut ui, "ship", &["--ask"]);
    let message = telegram.got(&mut ui, "Every start by a leader needs your approval.");
    telegram.press(ME, &message, "APPROVE");
    telegram.message(&mut ui, "Approved.");
    wait("added", || {
        ui.screen();
        runs(&home).len() == 1
    });
    // It would start without asking from then on.
    set(&mut ui, "ship", &[]);
    let message = telegram.got(&mut ui, "without asking");
    assert!(!message.1["reply_markup"].to_string().contains("APPROVE"));
    telegram.press(ME, &message, "REJECT");
    telegram.message(&mut ui, "Rejected.");
    assert!(ask(&mut ui, &["run", "start", "ship", "--project", "shop"]).ok);
    let message = telegram.got(&mut ui, "It starts right after you approve it.");
    assert!(!message.1["reply_markup"].to_string().contains("APPROVE"));
    assert!(runs(&home)[0].ask);
}

#[test]
fn writes_in_the_chosen_language() {
    let (mut ui, home, telegram) = connected(true);
    ui.click("[INFO]");
    ui.click("[LANGUAGE AUTO]");
    ui.click("[LANGUAGE ENGLISH]");
    // The screen changes at once, and keeps the same keys.
    ui.shows("[BAHASA INDONESIA]");
    ui.click("[ESC TUTUP]");
    ui.shows("KOTAK MASUK");
    let store = Store::load(&home, &home.join(".mandor")).unwrap();
    assert_eq!(store.language(), Language::Indonesian);
    propose(&mut ui, "login");
    let message = telegram.got(&mut ui, "worker baru · login");
    telegram.press(ME, &message, "TOLAK");
    telegram.message(&mut ui, "Ditolak.");
}

#[test]
fn pauses_until_nobody_looks() {
    let (mut ui, _, telegram) = connected(false);
    ui.size(130, 44);
    ui.click("PHONE]");
    ui.click("[PAUSE]");
    ui.shows("[PAUSED]");
    ui.click("[ESC CLOSE]");
    propose(&mut ui, "login");
    for _ in 0..30 {
        ui.screen();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(telegram.everything(), "[]");
    ui.app.watched(false);
    let text = telegram.got(&mut ui, "1 approval waiting: new worker").1;
    assert!(text["text"].as_str().unwrap().contains("turn on BUTTONS"));
    assert!(!ui.app.phone.paused);
}
