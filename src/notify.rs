//! Laptop notifications while the user is not looking at Mandor.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::language::{say, t};
use crate::notifier;
use crate::remote::news;

/// News close together is combined into one notification.
const GATHER: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 3000 });

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// There is a new proposal in the Inbox. Holds its name, for example "commit".
    Proposal(&'static str),
    /// Claude is waiting for an answer on its screen.
    Question,
    /// The leader has finished answering.
    Done,
}

/// What opens when the notification is clicked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Place {
    Inbox,
    Leader(String),
    /// Worker ID.
    Worker(String),
}

/// The latest thing that happened, for the bottom row.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct News {
    pub text: String,
    /// Something went wrong.
    pub bad: bool,
    pub place: Place,
    /// In seconds since 1970.
    pub at: u64,
}

#[derive(Debug, PartialEq)]
pub struct Note {
    pub title: String,
    pub body: String,
    pub place: Option<Place>,
}

struct Item {
    kind: Kind,
    leader: String,
    /// Worker or leader name.
    who: String,
    place: Place,
}

#[derive(Default)]
pub struct Alerts {
    waiting: Vec<Item>,
    since: Option<Instant>,
    /// Empty if the terminal never reports it.
    pub focused: Option<bool>,
    /// The place that opens when the last notification is clicked.
    pub place: Option<Place>,
}

impl Alerts {
    /// Task and diff contents are left out on purpose, because notifications can show on a
    /// locked screen.
    pub fn add(&mut self, kind: Kind, leader: &str, who: &str, place: Place) {
        self.waiting.push(Item {
            kind,
            leader: leader.into(),
            who: who.into(),
            place,
        });
        self.since.get_or_insert_with(Instant::now);
    }

    pub fn clear(&mut self) {
        self.waiting.clear();
        self.since = None;
    }

    /// Take the notification whose time has come.
    pub fn due(&mut self) -> Option<Note> {
        if self.since?.elapsed() < GATHER {
            return None;
        }
        let note = summary(&self.waiting);
        self.clear();
        (self.focused != Some(true)).then_some(note)
    }
}

fn summary(items: &[Item]) -> Note {
    let leader = items.first().map(|i| &i.leader);
    let same = leader.filter(|name| items.iter().all(|i| &i.leader == *name));
    let title = same.map_or("Mandor".into(), |name| format!("Mandor · {name}"));

    let mut proposals = Vec::new();
    let mut asking: Vec<&str> = Vec::new();
    for i in items {
        match i.kind {
            Kind::Proposal(what) => proposals.push((what, &i.who)),
            Kind::Question if !asking.contains(&i.who.as_str()) => asking.push(&i.who),
            _ => {}
        }
    }
    // The most urgent first: proposals, then questions, then a leader that finished.
    let rank = |i: &&Item| match i.kind {
        Kind::Proposal(_) => 0,
        Kind::Question => 1,
        Kind::Done => 2,
    };
    let place = items.iter().min_by_key(rank).map(|i| i.place.clone());
    let mut parts = Vec::new();
    match proposals[..] {
        [] => {}
        [(what, who)] => parts.push(say!("{}: {} needs your approval.", who, t(what))),
        _ => parts.push(say!("{} proposals need your approval.", proposals.len())),
    }
    if !asking.is_empty() {
        parts.push(say!("Waiting for your answer: {}.", asking.join(", ")));
    }
    if parts.is_empty() {
        parts.push(t("The leader finished answering.").into());
    }
    Note {
        title,
        body: parts.join(" "),
        place,
    }
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stderr(Stdio::null());
    let out = cmd.output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// ID of the terminal app Mandor runs in, set by macOS.
pub fn terminal() -> Option<String> {
    let id = std::env::var("__CFBundleIdentifier").ok()?;
    let safe = |c: char| c.is_ascii_alphanumeric() || ".-_".contains(c);
    (!id.is_empty() && !id.starts_with('-') && id.chars().all(safe)).then_some(id)
}

/// Whether this terminal app is in front. Used if the terminal does not report
/// it by itself.
pub fn terminal_in_front() -> bool {
    let Some(own) = terminal() else {
        return false;
    };
    let front = output("lsappinfo", &["front"]).unwrap_or_default();
    let info = output("lsappinfo", &["info", "-only", "bundleID", &front]);
    info.is_some_and(|text| text.contains(&format!("\"{own}\"")))
}

/// On macOS through `Mandor.app`, or directly if that app cannot be created. Elsewhere on the
/// computer that shows this Mandor, if there is one.
pub fn send(base: &Path, note: &Note) {
    if !cfg!(target_os = "macos") {
        let (title, body) = (note.title.clone(), note.body.clone());
        news::tell(&news::News::Note { title, body });
        return;
    }
    if terminal().is_some_and(|id| notifier::send(base, &id, note).is_ok()) {
        return;
    }
    // The text is sent as an argument, so it is never read as a script.
    let script = [
        "-e",
        "on run argv",
        "-e",
        "display notification (item 2 of argv) with title (item 1 of argv)",
        "-e",
        "end run",
        &note.title,
        &note.body,
    ];
    output("osascript", &script);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(items: &[(Kind, &str, &str)]) -> (String, String, Option<Place>) {
        let item = |(kind, leader, who): &(Kind, &str, &str)| Item {
            kind: kind.clone(),
            leader: leader.to_string(),
            who: who.to_string(),
            place: match kind {
                Kind::Proposal(_) => Place::Inbox,
                _ => Place::Worker(who.to_string()),
            },
        };
        let note = summary(&items.iter().map(item).collect::<Vec<_>>());
        (note.title, note.body, note.place)
    }

    #[test]
    fn merges_news_into_one_note() {
        let commit = Kind::Proposal("commit");
        let (title, body, _) = note(&[(commit.clone(), "shop", "login")]);
        assert_eq!(title, "Mandor · shop");
        assert_eq!(body, "login: commit needs your approval.");
        // A finished leader is not mentioned if there is something more important.
        let many = [
            (commit.clone(), "shop", "login"),
            (commit, "shop", "login"),
            (Kind::Done, "shop", "shop"),
            (Kind::Question, "other", "report"),
            (Kind::Question, "other", "report"),
        ];
        let (title, body, place) = note(&many);
        assert_eq!(place, Some(Place::Inbox));
        assert_eq!(note(&many[2..]).2, Some(Place::Worker("report".into())));
        assert_eq!(title, "Mandor");
        assert_eq!(
            body,
            "2 proposals need your approval. Waiting for your answer: report."
        );
        assert_eq!(
            note(&[(Kind::Done, "a", "a")]).1,
            "The leader finished answering."
        );
    }

    #[test]
    fn stays_quiet_while_user_is_watching() {
        let mut alerts = Alerts::default();
        alerts.add(Kind::Done, "a", "a", Place::Leader("a".into()));
        assert_eq!(alerts.due(), None, "still collecting");
        alerts.since = Instant::now().checked_sub(GATHER);
        assert!(alerts.due().is_some());
        alerts.focused = Some(true);
        alerts.add(Kind::Done, "a", "a", Place::Leader("a".into()));
        alerts.since = Instant::now().checked_sub(GATHER);
        assert_eq!(alerts.due(), None);
        assert!(alerts.waiting.is_empty());
    }
}
