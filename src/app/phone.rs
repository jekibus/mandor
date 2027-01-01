//! Tells the user on the phone what waits, while nobody uses Mandor.

mod plan;
mod press;
mod settings;
mod tell;
mod view;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use serde_json::Value;

use self::plan::{Plan, Typing};
use super::App;
use crate::inbox::batch::page;
use crate::ipc::Reply;
use crate::language::say;
use crate::notify::Place;
use crate::phone::api::{Api, Failure, SERVER};
use crate::phone::parts::split;
use crate::phone::quiz::Quiz;
use crate::phone::{Config, Group, View};
use crate::remote::news;

const TRIES: u8 = 5;
const CHECK: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 500 });

/// How long nobody used Mandor before the phone is told.
pub struct Pace {
    /// The terminal says that the user looks at something else.
    pub gone: Duration,
    /// It looks used, but the user may only be reading, or be gone.
    pub still: Duration,
    /// No terminal shows Mandor. Not at once, because a lost connection often comes back.
    pub none: Duration,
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
    /// Since when no terminal shows Mandor.
    left: Option<Instant>,
    /// The user wants no messages until they leave.
    pub paused: bool,
    /// What the phone already knows.
    told: HashSet<String>,
    /// Projects of each leader that finished answering.
    finished: Vec<Vec<PathBuf>>,
    since: Option<Instant>,
    checked: Option<Instant>,
    sent: Vec<Sent>,
    questions: Vec<Question>,
    plans: Vec<Plan>,
    typing: Vec<Typing>,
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
    Plan(String),
}

/// A message in a group. It is sent or changed until it shows what is wanted.
struct Sent {
    key: String,
    about: About,
    /// The project whose group it is in.
    group: Group,
    who: String,
    /// The part of the text before this one, which must arrive first.
    after: Option<String>,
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
                gone: Duration::from_secs(120),
                still: Duration::from_secs(180),
                none: Duration::from_secs(10),
                gather: Duration::from_secs(3),
            },
            seen: Instant::now(),
            touched: false,
            left: None,
            paused: false,
            told: HashSet::new(),
            finished: Vec::new(),
            since: None,
            checked: None,
            sent: Vec::new(),
            questions: Vec::new(),
            plans: Vec::new(),
            typing: Vec::new(),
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

    /// A terminal shows Mandor now, or none does.
    pub fn watched(&mut self, here: bool) {
        self.left = (!here).then(Instant::now);
        if here {
            news::forget_signs();
        }
    }

    /// Nobody can see the screen.
    fn unseen(&self) -> bool {
        self.left.is_some_and(|at| at.elapsed() >= self.pace.none)
            || (news::silent() && self.seen.elapsed() >= self.pace.none)
    }

    pub fn connected(&self) -> bool {
        !self.config.token.is_empty() && !self.config.groups.is_empty()
    }

    fn groups(&self, projects: &[PathBuf]) -> Vec<Group> {
        let all = projects.iter().filter_map(|p| self.config.groups.get(p));
        let mut found: Vec<Group> = Vec::new();
        for group in all {
            match found.iter_mut().find(|g| g.chat == group.chat) {
                // Private in one project means private for something that belongs to both.
                Some(known) => {
                    known.buttons &= group.buttons;
                    known.commands &= group.commands;
                }
                None => found.push(group.clone()),
            }
        }
        found
    }

    fn send(&mut self, key: String, group: &Group, who: String, about: About, want: View) {
        let mut want = want;
        let mut after = None;
        // A question changes with every answer, so it stays in one message.
        if !matches!(about, About::Question(..)) {
            let mut parts = split(&want.text);
            let count = parts.len();
            if count > 1 {
                let number = |n: usize, part: &str| format!("({n}/{count})\n{}", part.trim_end());
                want.text = number(count, &parts.pop().unwrap_or_default());
                for (part, n) in parts.iter().zip(1..) {
                    let own = self::key();
                    let before = after.replace(own.clone());
                    let view = View::plain(number(n, part));
                    self.push(own, group, String::new(), About::Note, view, before);
                }
            }
        }
        self.push(key, group, who, about, want, after);
    }

    fn push(
        &mut self,
        key: String,
        group: &Group,
        who: String,
        about: About,
        want: View,
        after: Option<String>,
    ) {
        self.sent.push(Sent {
            key,
            over: matches!(about, About::Note),
            about,
            group: group.clone(),
            who,
            after,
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
        for group in self.groups(projects) {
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
            self.phone.paused &= !self.phone.unseen();
            self.close_decided();
            self.type_plans();
            self.tell_phone();
        }
        self.send_phone();
        self.poll_phone();
    }

    fn away(&self) -> bool {
        if self.phone.unseen() {
            return true;
        }
        let pace = &self.phone.pace;
        let wait = match self.alerts.focused {
            Some(false) => pace.gone,
            _ => pace.still,
        };
        !self.phone.paused && self.phone.seen.elapsed() >= wait
    }

    /// Take the buttons away once it was decided on the computer.
    fn close_decided(&mut self) {
        self.see_questions();
        let pages: Vec<_> = match self.phone.sent.iter().any(|s| !s.over) {
            true => self.inbox.iter().map(page).collect(),
            false => return,
        };
        let why = self.store.language().say("Decided on the computer.");
        let phone = &mut self.phone;
        for sent in phone.sent.iter_mut().filter(|s| !s.over) {
            let open = match &sent.about {
                About::Note => false,
                About::Proposal(page) => pages.contains(page),
                About::Question(id, _) => phone.questions.iter().any(|q| &q.id == id),
                About::Plan(id) => {
                    let asked = phone.questions.iter().any(|q| &q.id == id);
                    asked || phone.plans.iter().any(|p| &p.id == id)
                }
            };
            if !open {
                sent.close(why);
            }
        }
    }

    fn send_phone(&mut self) {
        let now = Instant::now();
        let api = self.phone.api();
        self.phone.sent.retain(|s| {
            s.tries < TRIES && !(s.over && !s.busy && s.shown.as_ref() == Some(&s.want))
        });
        let all = self.phone.sent.iter();
        let coming: HashSet<_> = all.map(|s| s.key.clone()).collect();
        let mut calls = Vec::new();
        for s in &mut self.phone.sent {
            let due = s.again.is_none_or(|at| now >= at);
            // The part before it is taken off the list once it has arrived.
            s.after.take_if(|key| !coming.contains(key));
            if s.busy || !due || s.after.is_some() || s.shown.as_ref() == Some(&s.want) {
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
        let (mut moved, mut failed) = (None, false);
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
                        failed = true;
                        let news = say!("The phone was not told: {}", e.text);
                        self.add_news(news, true, Place::Inbox);
                    }
                }
            }
        }
        if failed {
            // Nobody may approve what they could not read.
            let why = self.store.language();
            let why = why.say("A part of this did not arrive. Decide it on the computer.");
            let mut lost = vec![key.to_string()];
            for s in &mut self.phone.sent {
                if s.after.as_ref().is_some_and(|key| lost.contains(key)) {
                    lost.push(s.key.clone());
                    s.close(why);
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
