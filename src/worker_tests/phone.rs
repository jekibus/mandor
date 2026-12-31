//! Tests the Telegram groups with a fake server, from the bot token to the answers.

mod more;

use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crossterm::event::{Event, KeyCode};
use serde_json::{Value, json};

use super::{ask, propose, send, setup, wait};
use crate::phone::{Config, Group};
use crate::store::Store;
use crate::ui_tests::Ui;

const TOKEN: &str = "123456:ABCdefGHIjklMNOpqrSTUvw";
const ME: i64 = 7;
const CHAT: i64 = -50;

/// Remembers the calls, and hands out updates.
#[derive(Clone, Default)]
struct Telegram {
    calls: Arc<Mutex<Vec<(String, Value)>>>,
    updates: Arc<Mutex<VecDeque<Value>>>,
}

impl Telegram {
    fn start(ui: &mut Ui) -> Self {
        let own = Self::default();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        ui.app.phone.server = format!("http://{}", listener.local_addr().unwrap());
        let pace = &mut ui.app.phone.pace;
        for time in [&mut pace.gone, &mut pace.still, &mut pace.none] {
            *time = Duration::ZERO;
        }
        ui.app.phone.pace.gather = Duration::from_millis(100);
        let server = own.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let server = server.clone();
                std::thread::spawn(move || server.answer(stream));
            }
        });
        own
    }

    fn answer(&self, mut stream: std::net::TcpStream) -> Option<()> {
        let mut input = BufReader::new(stream.try_clone().ok()?);
        let (mut first, mut size) = (String::new(), 0);
        input.read_line(&mut first).ok()?;
        loop {
            let mut line = String::new();
            input.read_line(&mut line).ok()?;
            let line = line.trim().to_lowercase();
            if let Some(length) = line.strip_prefix("content-length:") {
                size = length.trim().parse().ok()?;
            }
            if line.is_empty() {
                break;
            }
        }
        let mut body = vec![0; size];
        input.read_exact(&mut body).ok()?;
        let body: Value = serde_json::from_slice(&body).ok()?;
        let path = first.split(' ').nth(1)?;
        let method = path.strip_prefix(&format!("/bot{TOKEN}/"))?.to_string();
        let mut calls = self.calls.lock().unwrap();
        let result = match method.as_str() {
            "getMe" => json!({"username": "my_bot"}),
            "getUpdates" if body["offset"] == -1 => json!([]),
            "getUpdates" => {
                let all: Vec<_> = self.updates.lock().unwrap().drain(..).collect();
                json!(all)
            }
            _ => json!({"message_id": calls.len()}),
        };
        if method != "getUpdates" {
            calls.push((method, body));
        }
        drop(calls);
        std::thread::sleep(Duration::from_millis(10));
        let text = json!({"ok": true, "result": result}).to_string();
        let size = text.len();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\ncontent-length: {size}\r\nconnection: close\r\n\r\n{text}"
        )
        .ok()
    }

    /// Wait for a message or change that contains this, and return its number and content.
    fn got(&self, ui: &mut Ui, text: &str) -> (i64, Value) {
        self.find(ui, text, |_| true)
    }

    /// The same, but not the short answers to a button.
    fn message(&self, ui: &mut Ui, text: &str) -> (i64, Value) {
        self.find(ui, text, |body| !body["chat_id"].is_null())
    }

    fn find(&self, ui: &mut Ui, text: &str, wanted: fn(&Value) -> bool) -> (i64, Value) {
        let mut found = None;
        wait(text, || {
            ui.screen();
            let calls = self.calls.lock().unwrap();
            let has = |b: &Value| wanted(b) && b["text"].as_str().is_some_and(|t| t.contains(text));
            found = calls
                .iter()
                .enumerate()
                .rev()
                .find(|(_, c)| has(&c.1))
                .map(|(i, c)| {
                    let id = c.1["message_id"].as_i64().unwrap_or(i as i64);
                    (id, c.1.clone())
                });
            found.is_some()
        });
        found.unwrap()
    }

    fn everything(&self) -> String {
        format!("{:?}", self.calls.lock().unwrap())
    }

    fn push(&self, mut update: Value) {
        static NEXT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1);
        update["update_id"] = NEXT
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            .into();
        self.updates.lock().unwrap().push_back(update);
    }

    /// Press the button with this label, as this user.
    fn press(&self, from: i64, (id, body): &(i64, Value), label: &str) {
        let rows = body["reply_markup"]["inline_keyboard"].as_array().unwrap();
        let mut all = rows.iter().flat_map(|r| r.as_array().unwrap());
        let button = all.find(|b| b["text"].as_str().unwrap().contains(label));
        let data = &button.unwrap_or_else(|| panic!("no {label} in {body}"))["callback_data"];
        self.push(
            json!({"callback_query": {"id": "1", "from": {"id": from}, "data": data,
            "message": {"message_id": id, "chat": {"id": CHAT}}}}),
        );
    }
}

/// Connected already.
fn connected(buttons: bool) -> (Ui, std::path::PathBuf, Telegram) {
    let (_, home) = setup();
    let group = Group {
        chat: CHAT,
        title: "Shop".into(),
        owner: ME,
        buttons,
        commands: false,
    };
    let config = Config {
        token: TOKEN.into(),
        bot: "my_bot".into(),
        groups: [(home.join("shop"), group)].into(),
    };
    config.save(&home.join(".mandor")).unwrap();
    let mut ui = Ui::empty(&home);
    // Before the first draw, so that nothing goes to the real server.
    let telegram = Telegram::start(&mut ui);
    ui.app.close_popup();
    ui.click("○  alfa");
    ui.shows("❯");
    (ui, home, telegram)
}

fn has_buttons(body: &Value) -> bool {
    !body["reply_markup"]["inline_keyboard"]
        .as_array()
        .unwrap()
        .is_empty()
}

#[test]
fn connects_a_group_that_only_gets_counts() {
    let (mut ui, home) = setup();
    let telegram = Telegram::start(&mut ui);
    ui.size(130, 44);
    ui.click("PHONE]");
    ui.shows("@BotFather");
    ui.app.handle(Event::Paste("nonsense".into()));
    ui.click("[ENTER SAVE]");
    ui.shows("not a bot token");
    ui.app.handle(Event::Key(KeyCode::Char('u').into()));
    for _ in 0..9 {
        ui.app.handle(Event::Key(KeyCode::Backspace.into()));
    }
    ui.app.handle(Event::Paste(format!(" {TOKEN}\n")));
    ui.hides(TOKEN);
    ui.click("[ENTER SAVE]");
    ui.shows("@my_bot");
    ui.shows("not connected");
    ui.click("[CONNECT]");
    ui.size(120, 30);
    ui.shows("Open this link on your phone");
    ui.size(120, 60);
    ui.shows("Scan this with your phone");
    let screen = ui.screen();
    let code = screen.split("startgroup=").nth(1).unwrap();
    let code = code.split_whitespace().next().unwrap().to_string();
    let start = |code: &str| {
        json!({"message": {"text": format!("/start@my_bot {code}"), "from": {"id": ME},
        "chat": {"id": CHAT, "type": "supergroup", "title": "Shop news"}}})
    };
    ui.shows(&format!("/start@my_bot {code}"));
    ui.click("[COPY COMMAND]");
    ui.shows("Copied.");
    telegram.push(start("0000000000000000"));
    telegram.push(start(&code));
    ui.shows("Shop news");
    ui.shows("[BUTTONS OFF]");
    telegram.got(&mut ui, "Connected: this group gets the news of shop.");
    ui.click("[TEST]");
    telegram.got(&mut ui, "Test: this group");
    ui.click("[ESC CLOSE]");
    let saved = Config::load(&home.join(".mandor"));
    let group = &saved.groups[&home.join("shop")];
    assert!((group.chat, group.owner, group.buttons) == (CHAT, ME, false));

    propose(&mut ui, "login");
    let body = telegram.got(&mut ui, "1 approval waiting: new worker").1;
    assert!(!has_buttons(&body));
    // A question stays on the screen, and nothing of it is sent.
    let args = [
        "ask",
        "",
        "{\"questions\":[{\"question\":\"Secret?\"}]}",
        "q1",
    ];
    assert_eq!(ask(&mut ui, &args).text, "");
    let all = telegram.everything();
    assert!(!all.contains("login") && !all.contains("do this") && !all.contains("Secret"));
}

#[test]
fn decides_from_the_phone() {
    let (mut ui, home, telegram) = connected(true);
    let worktree = home.join(".mandor/worktrees/shop/login");
    propose(&mut ui, "login");
    let message = telegram.got(&mut ui, "new worker · login");
    assert!(message.1["text"].as_str().unwrap().contains("do this"));
    telegram.press(ME + 1, &message, "APPROVE");
    telegram.got(&mut ui, "Only the person who connected this group");
    assert!(!worktree.exists());
    telegram.press(ME, &message, "APPROVE");
    ui.shows("●  login job");
    let (id, body) = telegram.message(&mut ui, "Approved.");
    assert!(id == message.0 && !has_buttons(&body));
    // The same button does nothing any more.
    telegram.press(ME, &message, "REJECT");
    telegram.got(&mut ui, "This is not waiting any more.");

    // Commits of one worker are decided in their order, without showing code.
    for name in ["a", "b"] {
        fs::write(worktree.join(name), "hidden text\n").unwrap();
        let text = format!("add {name}");
        let args = [
            "worker",
            "commit",
            "login",
            "--file",
            name,
            "--message",
            &text,
        ];
        assert!(ask(&mut ui, &args).ok);
    }
    let first = telegram.got(&mut ui, "add a");
    let second = telegram.got(&mut ui, "add b");
    assert!(first.1["text"].as_str().unwrap().contains("1 files, +1 -0"));
    telegram.press(ME, &second, "APPROVE");
    telegram.got(&mut ui, "Decide the earlier one of this worker first.");
    ui.shows("INBOX (2)");
    telegram.press(ME, &first, "APPROVE");
    ui.shows("INBOX (1)");
    // Decided on the computer, so its buttons go away.
    ui.click("INBOX]");
    ui.click("[R REJECT]");
    let (id, body) = telegram.message(&mut ui, "Decided on the computer.");
    assert!(id == second.0 && !has_buttons(&body));
    assert!(!telegram.everything().contains("hidden text"));
}

#[test]
fn commands_are_not_approved_from_the_phone() {
    let (mut ui, home, telegram) = connected(true);
    let args = [
        "run",
        "set",
        "ship",
        "--project",
        "shop",
        "--command",
        "echo secret",
    ];
    assert!(ask(&mut ui, &args).ok);
    let message = telegram.got(&mut ui, "Approve it on the computer.");
    let text = message.1.to_string();
    assert!(!text.contains("\"APPROVE\"") && text.contains("echo secret"));
    assert!(text.contains("turn on COMMANDS"));
    // Also not with a button that was made up.
    let mut forged = message.clone();
    let button = &mut forged.1["reply_markup"]["inline_keyboard"][0][0];
    let data = button["callback_data"]
        .as_str()
        .unwrap()
        .replace(":no", ":yes");
    button["callback_data"] = data.into();
    telegram.press(ME, &forged, "REJECT");
    telegram.press(ME, &message, "REJECT");
    telegram.message(&mut ui, "Rejected.");
    ui.shows(" INBOX ──");
    let store = Store::load(&home, &home.join(".mandor")).unwrap();
    assert!(store.runs(&home.join("shop")).is_empty());
}

#[test]
fn answers_questions_from_the_phone() {
    let (mut ui, _, telegram) = connected(true);
    let input = json!({"questions": [
        {"question": "Branch?", "options": [{"label": "dev"}, {"label": "main"}], "multiSelect": false},
        {"question": "Issues?", "options": [{"label": "one"}, {"label": "two"}], "multiSelect": true},
    ]});
    let reply = send(&mut ui, &["ask", "", &input.to_string(), "q1"]);
    let message = telegram.got(&mut ui, "question 1 of 2");
    telegram.press(ME, &message, "main");
    let message = telegram.got(&mut ui, "question 2 of 2");
    telegram.press(ME, &message, "two");
    let message = telegram.got(&mut ui, "question 2 of 2");
    // Somebody else, and then the user, answers in their own words.
    for (from, text) in [(ME + 1, "wrong"), (ME, "and three")] {
        telegram.push(
            json!({"message": {"text": text, "from": {"id": from}, "chat": {"id": CHAT},
            "reply_to_message": {"message_id": message.0}}}),
        );
    }
    let message = telegram.got(&mut ui, "Your own answer: and three");
    telegram.press(ME, &message, "NEXT");
    let message = telegram.got(&mut ui, "your answers");
    assert!(reply.try_recv().is_err());
    telegram.press(ME, &message, "SEND");
    telegram.got(&mut ui, "Sent to Claude.");
    let answer: Value = serde_json::from_str(&reply.recv().unwrap().text).unwrap();
    assert_eq!(
        answer["answers"],
        json!({"Branch?": "main", "Issues?": "two, and three"})
    );
    assert_eq!(answer["questions"], input["questions"]);

    // Answered on the screen: the message closes.
    let reply = send(&mut ui, &["ask", "", &input.to_string(), "q2"]);
    wait("asked again", || {
        ui.screen();
        telegram.everything().matches("question 1 of 2").count() == 2
    });
    ask(&mut ui, &["hook", "", "PostToolUse", ""]);
    telegram.message(&mut ui, "Decided on the computer.");
    assert!(reply.recv().is_err());
}

#[test]
fn quiet_while_the_user_is_here() {
    let (mut ui, _, telegram) = connected(false);
    ui.app.phone.pace.still = Duration::from_millis(700);
    ui.app.phone.used();
    propose(&mut ui, "login");
    std::thread::sleep(Duration::from_millis(300));
    ui.screen();
    std::thread::sleep(Duration::from_millis(150));
    ui.screen();
    assert_eq!(telegram.everything(), "[]");
    // Still waiting after the user left.
    telegram.got(&mut ui, "1 approval waiting");
    ui.app.phone.used();
    std::thread::sleep(Duration::from_millis(900));
    for _ in 0..20 {
        ui.screen();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        telegram.everything().matches("waiting").count(),
        1,
        "only once"
    );
}
