//! What waits for the user: Claude's questions and proposals, in the left column and the Inbox dialog.

use ratatui::layout::Position;

use super::{App, Popup, Proposal};
use crate::inbox::all::{self, Entry};
use crate::inbox::list;
use crate::session::Session;
use crate::text::{ago, now};

/// One row in the Inbox.
pub(super) enum Waiting {
    /// Session number, and what it is waiting for.
    Session(usize, &'static str),
    Proposal(usize),
}

impl App {
    /// What waits for the user: Claude's questions first, because it stands still until answered.
    pub(super) fn waiting(&self) -> Vec<Waiting> {
        let sessions = self.sessions.iter().enumerate();
        let asking = sessions.filter(|(_, s)| !self.switching(s));
        let asking = asking.filter_map(|(i, s)| Some(Waiting::Session(i, s.waiting()?)));
        let proposals = (0..self.inbox.len()).map(Waiting::Proposal);
        asking.chain(proposals).collect()
    }

    /// Stopped at the limit, and the proposal to switch accounts is already in the Inbox.
    fn switching(&self, s: &Session) -> bool {
        let same = |p: &&Proposal| match p.about_leader() {
            true => s.leader.as_ref() == Some(&p.worker.leader),
            false => s.worker.as_ref() == Some(&p.worker.session_id),
        };
        let mut switches = self.inbox.iter().filter(|p| p.switches());
        switches.any(|p| same(&p))
    }

    pub(super) fn inbox_rows(&self) -> Vec<(&'static str, String)> {
        let row = |w: Waiting| match w {
            Waiting::Session(i, kind) => (kind, self.sessions[i].name.clone()),
            Waiting::Proposal(i) => {
                let p = &self.inbox[i];
                (p.title(), p.label().into())
            }
        };
        self.waiting().into_iter().map(row).collect()
    }

    /// Open the next waiting item. After the last question, go on to the proposals.
    pub(super) fn open_waiting(&mut self) {
        let waiting = self.waiting();
        let asking = |w: &Waiting| match w {
            Waiting::Session(i, _) => Some(*i),
            Waiting::Proposal(_) => None,
        };
        let sessions: Vec<_> = waiting.iter().filter_map(asking).collect();
        let here = sessions.iter().position(|i| *i == self.active);
        let next = here.map_or(0, |i| i + 1);
        match sessions.get(next) {
            Some(i) => self.show_session(*i),
            None if !self.inbox.is_empty() => self.open_inbox(),
            None => sessions
                .first()
                .into_iter()
                .for_each(|i| self.show_session(*i)),
        }
    }

    pub(super) fn show_session(&mut self, i: usize) {
        self.select(i);
        if let Some(desk) = self.desk() {
            desk.show_claude();
        }
    }

    /// Clicking in the Inbox list opens the session that asks, or that proposal.
    pub(super) fn inbox_click(&mut self, pos: Position) {
        if self.waiting().is_empty() {
            return;
        }
        let row = usize::from(pos.y - self.areas.inbox.y);
        let shown = list::rows(self.waiting().len(), self.areas.inbox.height);
        match row.checked_sub(1) {
            Some(i) if i < shown => self.pick(i),
            // The title, [OPEN], and the "+2 more" row show everything.
            _ => self.popups.push(Popup::All(all::List::default())),
        }
    }

    /// Show a worker: its proposal in the Inbox, its session, or the worker list if it stopped,
    /// because reopening a session is up to the user.
    pub(super) fn open_owner(&mut self, id: &str) {
        if let Some(i) = self.inbox.iter().position(|p| p.worker.session_id == id) {
            self.raise(i);
            return self.open_inbox();
        }
        let mut sessions = self.sessions.iter();
        match sessions.position(|s| s.alive() && s.worker.as_deref() == Some(id)) {
            Some(i) => self.show_session(i),
            None => self.open_manager(),
        }
    }

    fn pick(&mut self, i: usize) {
        match self.waiting().get(i) {
            Some(Waiting::Session(i, _)) => self.show_session(*i),
            Some(Waiting::Proposal(i)) => self.show_proposal(*i),
            None => {}
        }
    }

    pub(super) fn show_proposal(&mut self, i: usize) {
        self.raise(i);
        self.open_inbox();
    }

    pub(super) fn listed(&mut self, outcome: all::Outcome) {
        match outcome {
            all::Outcome::Stay => {}
            all::Outcome::Close => self.close_popup(),
            all::Outcome::Open(i) => self.pick(i),
            all::Outcome::ApproveAll => self.ask_batch(),
        }
    }

    /// Close the list when nothing is waiting any more.
    pub(super) fn close_empty_list(&mut self) {
        let is_list = |p: &Popup| matches!(p, Popup::All(_));
        if self.popups.last().is_some_and(is_list) && self.waiting().is_empty() {
            self.close_popup();
        }
    }

    /// Content of the Inbox dialog.
    pub(super) fn waiting_entries(&self) -> Vec<Entry> {
        if !self.popups.iter().any(|p| matches!(p, Popup::All(_))) {
            return Vec::new();
        }
        let entry = |w: Waiting| match w {
            Waiting::Session(i, kind) => {
                let s = &self.sessions[i];
                Entry {
                    kind,
                    name: s.name.clone(),
                    time: time(s.asked),
                    detail: s.asks(),
                }
            }
            Waiting::Proposal(i) => {
                let p = &self.inbox[i];
                Entry {
                    kind: p.title(),
                    name: p.label().into(),
                    time: time(Some(p.at)),
                    detail: about(p),
                }
            }
        };
        self.waiting().into_iter().map(entry).collect()
    }

    /// Move to the top. Proposals of one worker build on each other, for example a push
    /// after a commit, so the first proposal of that worker is the one moved up.
    fn raise(&mut self, i: usize) {
        let Some(w) = self.inbox.get(i).map(|p| p.worker.clone()) else {
            return;
        };
        let same = |w: &crate::store::Worker, x: &crate::store::Worker| {
            !w.name.is_empty() && w.session_id == x.session_id
        };
        let first = self.inbox.iter().position(|p| same(&w, &p.worker));
        let proposal = self.inbox.remove(first.unwrap_or(i));
        self.inbox.insert(0, proposal);
    }
}

fn time(since: Option<u64>) -> String {
    since.map_or(String::new(), |at| ago(now().saturating_sub(at)))
}

/// The project and the first line of its content. The rest is in the proposal.
fn about(p: &Proposal) -> String {
    let project = p.worker.project.file_name();
    let project = project.map(|n| n.to_string_lossy().into_owned());
    let text = p.text.lines().find(|l| !l.trim().is_empty());
    let parts = project.into_iter().chain(text.map(String::from));
    parts.collect::<Vec<_>>().join(" · ")
}
