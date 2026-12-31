//! Tells the user on the phone what waits, while nobody uses Mandor.

mod press;
mod settings;
mod tell;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::App;
use crate::inbox::batch::page;
use crate::ipc::Reply;
use crate::notify::Place;
use crate::phone::api::{Api, Failure, SERVER};
use crate::phone::quiz::Quiz;
use crate::phone::{Config, Group, View};

const TRIES: u8 = 5;
const CHECK: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 500 });

/// How long nobody used Mandor before the phone is told.
pub struct Pace {
    /// The terminal says that the user looks at something else.
    pub gone: Duration,
    /// It looks used, but a closed laptop does not say that it is closed.
    pub still: Duration,
    /// News close together is combined.
    pub gather: Duration,
}

pub struct Phone {
    config: Config,
    pub server: String,
    pub pace: Pace,
    /// The last key, click, or button on the phone.
    seen: Instant,
    /// A button was pressed on the phone, so the vault is in use.
    pub touched: bool,
    /// What the phone already knows.
    told: HashSet<String>,
    /// Projects of each leader that finished answering.
    finished: Vec<Vec<PathBuf>>,
    since: Option<Instant>,
    checked: Option<Instant>,
    sent: Vec<Sent>,
    questions: Vec<Question>,
    /// The next update to ask for. `None` until older ones are skipped.
    offset: Option<i64>,
    polling: bool,
    again: Option<Instant>,
    /// The project to connect, and its code.
    connecting: Option<(PathBuf, String)>,
}

/// Claude asks something, and its hook waits for an answer.
struct Question {
    /// The connection of its hook.
    id: String,
    leader: String,
    /// Empty if the leader itself asks.
    worker: String,
    input: Value,
    reply: Sender<Reply>,
    /// Its dialog was seen on the screen.
    seen: bool,
}

enum About {
    Note,
    /// The proposal as it was sent. If it changed, its buttons do nothing.
    Proposal(String),
    Question(String, Quiz),
}

/// A message in a group. It is sent or changed until it shows what is wanted.
struct Sent {
    key: String,
    about: About,
    /// The project whose group it is in.
    group: Group,
    who: String,
    message: Option<i64>,
    shown: Option<View>,
    want: View,
    busy: bool,
    tries: u8,
    again: Option<Instant>,
    over: bool,
}

impl Phone {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            server: server(),
            pace: Pace {
                gone: Duration::from_secs(30),
                still: Duration::from_secs(120),
                gather: Duration::from_secs(3),
            },
            seen: Instant::now(),
            touched: false,
            told: HashSet::new(),
            finished: Vec::new(),
            since: None,
            checked: None,
            sent: Vec::new(),
            questions: Vec::new(),
            offset: None,
            polling: false,
            again: None,
            connecting: None,
        }
    }

    fn api(&self) -> Api {
        Api {
            server: self.server.clone(),
            token: self.config.token.clone(),
        }
    }

    /// The user is here, so what finished before does not need to be told.
    pub fn used(&mut self) {
        self.seen = Instant::now();
        self.finished.clear();
        self.since = None;
    }

    pub fn connected(&self) -> bool {
        !self.config.token.is_empty() && !self.config.groups.is_empty()
    }

    fn groups(&self, projects: &[PathBuf]) -> Vec<&Group> {
        let all = projects.iter().filter_map(|p| self.config.groups.get(p));
        let mut found: Vec<&Group> = Vec::new();
        for group in all {
            match found.iter_mut().find(|g| g.chat == group.chat) {
                // Private in one project means private for something that belongs to both.
                Some(known) if !group.buttons => *known = group,
                Some(_) => {}
                None => found.push(group),
            }
        }
        found
    }

    fn send(&mut self, key: String, group: &Group, who: String, about: About, want: View) {
        self.sent.push(Sent {
            key,
            over: matches!(about, About::Note),
            about,
            group: group.clone(),
            who,
            message: None,
            shown: None,
            want,
            busy: false,
            tries: 0,
            again: None,
        });
    }

    fn note(&mut self, group: &Group, text: String) {
        self.send(key(), group, String::new(), About::Note, View::plain(text));
    }

    fn say(&mut self, projects: &[PathBuf], text: &str) {
        let groups: Vec<_> = self.groups(projects).into_iter().cloned().collect();
        for group in groups {
            self.note(&group, text.into());
        }
    }
}

impl App {
    /// Called on every draw.
    pub(super) fn update_phone(&mut self) {
        if self.phone.config.token.is_empty() {
            return;
        }
        // Compares whole proposals, so not on every draw.
        if self.phone.checked.is_none_or(|at| at.elapsed() >= CHECK) {
            self.phone.checked = Some(Instant::now());
            self.close_decided();
            self.tell_phone();
        }
        self.send_phone();
        self.poll_phone();
    }

    fn away(&self) -> bool {
        let pace = &self.phone.pace;
        let wait = match self.alerts.focused {
            Some(false) => pace.gone,
            _ => pace.still,
        };
        self.phone.seen.elapsed() >= wait
    }

    /// Take the buttons away once it was decided on the computer.
    fn close_decided(&mut self) {
        self.see_questions();
        let pages: Vec<_> = match self.phone.sent.iter().any(|s| !s.over) {
            true => self.inbox.iter().map(page).collect(),
            false => return,
        };
        let phone = &mut self.phone;
        for sent in phone.sent.iter_mut().filter(|s| !s.over) {
            let open = match &sent.about {
                About::Note => false,
                About::Proposal(page) => pages.contains(page),
                About::Question(id, _) => phone.questions.iter().any(|q| &q.id == id),
            };
            if !open {
                sent.close("Decided on the computer.");
            }
        }
    }

    fn send_phone(&mut self) {
        let now = Instant::now();
        let api = self.phone.api();
        self.phone.sent.retain(|s| {
            s.tries < TRIES && !(s.over && !s.busy && s.shown.as_ref() == Some(&s.want))
        });
        let mut calls = Vec::new();
        for s in &mut self.phone.sent {
            let due = s.again.is_none_or(|at| now >= at);
            if s.busy || !due || s.shown.as_ref() == Some(&s.want) {
                continue;
            }
            s.busy = true;
            let mut body = s.want.body(s.group.chat);
            if let Some(id) = s.message {
                body["message_id"] = id.into();
            }
            let method = if s.message.is_some() {
                "editMessageText"
            } else {
                "sendMessage"
            };
            calls.push((s.key.clone(), s.want.clone(), method, body));
        }
        for (key, view, method, body) in calls {
            let api = api.clone();
            self.work(
                move || api.call(method, &body),
                move |app, result| app.phone_sent(&key, view, result),
            );
        }
    }

    fn phone_sent(&mut self, key: &str, view: View, result: Result<Value, Failure>) {
        let mut moved = None;
        if let Some(s) = self.phone.sent.iter_mut().find(|s| s.key == key) {
            s.busy = false;
            match result {
                Ok(answer) => {
                    s.message = s.message.or(answer["message_id"].as_i64());
                    (s.shown, s.tries) = (Some(view), 0);
                }
                Err(e) if e.text.contains("not modified") => s.shown = Some(view),
                Err(e) => {
                    s.tries += 1;
                    let wait = Duration::from_secs(e.wait.unwrap_or(5));
                    s.again = Some(Instant::now() + wait);
                    moved = e.moved.map(|to| (s.group.chat, to));
                    if s.tries == TRIES {
                        let news = format!("The phone was not told: {}", e.text);
                        self.add_news(news, true, Place::Inbox);
                    }
                }
            }
        }
        if let Some((from, to)) = moved {
            self.phone_moved(from, to);
        }
    }
}

/// Another one only in development, to try it with a fake server.
fn server() -> String {
    let other = std::env::var("MANDOR_TELEGRAM").ok();
    let other = other.filter(|_| cfg!(debug_assertions));
    other.unwrap_or_else(|| SERVER.into())
}

/// Only valid while this Mandor runs, so old buttons never do anything.
fn key() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..16].into()
}

impl Sent {
    fn close(&mut self, why: &str) {
        self.want = self.want.closed(why);
        self.over = true;
    }
}
