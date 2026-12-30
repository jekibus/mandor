//! Creating, resuming, closing, and moving between leaders.

use anyhow::Result;

use super::{App, Popup};
use crate::columns::Branch;
use crate::files::Mode;
use crate::search::{self, Entry, Kind, Target};
use crate::session::Session;
use crate::store::{Choices, Leader};
use crate::view::Buttons;

impl App {
    /// Go to the leader. If already on a leader, go to the next one.
    pub(super) fn next_leader(&mut self) {
        let count = self.sessions.len();
        let mut order = (1..=count).map(|n| (self.active + n) % count);
        if let Some(i) = order.find(|i| self.sessions[*i].leader.is_some()) {
            self.select(i);
        }
    }

    /// Leaders that are not open, most recently used first.
    pub(super) fn old_leaders(&self) -> Vec<Leader> {
        let open = |l: &Leader| {
            let mut names = self.sessions.iter().map(|s| s.leader.as_deref());
            names.any(|n| n == Some(&l.name))
        };
        let all = self.store.leaders().into_iter();
        all.filter(|l| !open(l)).collect()
    }

    /// Everything that can be searched: open sessions, then old leaders.
    fn entries(&self) -> Vec<Entry> {
        let sessions = self.sessions.iter().enumerate().map(|(i, s)| Entry {
            text: format!("●  {}  {}", s.name, s.info().title),
            target: Target::Session(i),
        });
        let old = self.old_leaders().into_iter().map(|l| Entry {
            text: format!("○  {} {}  past leader", l.name, l.account),
            target: Target::Leader(l.name),
        });
        sessions.chain(old).collect()
    }

    /// Content of the Find popup: branches if opened from the Inbox, otherwise sessions and leaders.
    pub(super) fn found(&self, kind: Kind) -> Vec<Entry> {
        match kind {
            Kind::Open => {
                let mut all = self.entries();
                // Without search text, a file list would only bury the sessions.
                match self.popups.last() {
                    Some(Popup::Search(s)) if !s.query.applied().trim().is_empty() => {
                        all.extend(self.found_files(s.query.applied()));
                    }
                    _ => {}
                }
                return all;
            }
            Kind::File => {
                return match self.popups.last() {
                    Some(Popup::Search(s)) => self.found_files(s.query.applied()),
                    _ => Vec::new(),
                };
            }
            Kind::Item => return self.item_entries(),
            Kind::Status => return self.status_entries(),
            Kind::Branch => {}
        }
        let bases = self.inbox.first().and_then(|p| p.bases());
        let names = bases.into_iter().flat_map(|b| b.names.iter());
        let entry = |name: &String| Entry {
            text: name.clone(),
            target: Target::Branch(name.clone()),
        };
        names.map(entry).collect()
    }

    /// What the top popup is searching.
    pub(super) fn seeks(&self) -> Kind {
        match self.popups.last() {
            Some(Popup::Search(search)) => search.kind,
            _ => Kind::Open,
        }
    }

    pub(super) fn searched(&mut self, outcome: search::Outcome) {
        match outcome {
            search::Outcome::Stay => {}
            search::Outcome::Close => self.close_popup(),
            search::Outcome::Open(Target::Session(i)) => {
                self.active = i;
                self.popups.clear();
            }
            search::Outcome::Open(Target::Leader(name)) => self.resume(&name),
            search::Outcome::Open(Target::File(path)) => {
                self.popups.clear();
                self.open_file(path, Mode::Full);
            }
            search::Outcome::Open(Target::Text(hit)) => {
                self.popups.clear();
                self.open_line(hit.path, hit.line);
            }
            search::Outcome::Open(Target::Item(number)) => {
                // Closed first, because an issue in progress opens something else.
                self.close_popup();
                self.toggle_item(number);
            }
            search::Outcome::Open(Target::Status(status)) => {
                self.close_popup();
                self.pick_status(status);
            }
            search::Outcome::Open(Target::Branch(name)) => {
                self.pick_base(name);
                self.close_popup();
            }
        }
    }

    pub(super) fn start_leader(&mut self, name: &str, choices: Choices) -> Result<()> {
        let spec = self.store.new_leader(name, choices)?;
        let opened = self.open(&spec);
        if opened.is_err() {
            self.store.forget_last_leader()?;
        }
        opened
    }

    /// Resume an old leader. Only called when the user chooses it.
    pub(super) fn resume(&mut self, name: &str) {
        let spec = self.store.resume_leader(name);
        match spec.and_then(|spec| self.open(&spec)) {
            Ok(()) => self.popups.clear(),
            Err(e) => self.notice(&e),
        }
    }

    pub(super) fn ask_delete(&mut self, name: String) {
        self.popups.push(Popup::Delete(name, Buttons::default()));
    }

    /// Name of the leader a session belongs to: its own, or that of the worker.
    pub(super) fn leader_of<'a>(&'a self, s: &'a Session) -> Option<&'a str> {
        let worker = || self.store.worker_by_id(s.worker.as_ref()?);
        s.leader.as_deref().or_else(|| Some(&worker()?.leader))
    }

    /// Put open workers right below their leader. The rest keeps its order.
    pub(super) fn group(&mut self) {
        let rank = |(i, s): (usize, &Session)| {
            let name = self.leader_of(s);
            let mut all = self.sessions.iter();
            let top = name.and_then(|_| all.position(|l| l.leader.as_deref() == name));
            (top.unwrap_or(i), s.leader.is_none() && top.is_some(), i)
        };
        let ranks: Vec<_> = self.sessions.iter().enumerate().map(rank).collect();
        if ranks.is_sorted() {
            return;
        }
        let mut all: Vec<_> = ranks.into_iter().zip(self.sessions.drain(..)).collect();
        all.sort_by_key(|(rank, _)| *rank);
        let active = all.iter().position(|((_, _, i), _)| *i == self.active);
        self.active = active.unwrap_or(0);
        self.sessions = all.into_iter().map(|(_, s)| s).collect();
    }

    /// How each session hangs below its leader in the left column.
    pub(super) fn branches(&self) -> Vec<Branch> {
        let mut top = None;
        let below = self.sessions.iter().map(|s| {
            if s.leader.is_some() {
                top = s.leader.as_deref();
                return false;
            }
            top.is_some() && self.leader_of(s) == top
        });
        let below: Vec<bool> = below.collect();
        let branch = |(i, child): (usize, &bool)| Branch {
            child: *child,
            more: below.get(i + 1) == Some(&true),
        };
        below.iter().enumerate().map(branch).collect()
    }

    /// A session that exits normally, for example with `/exit`, is closed right away.
    pub(super) fn close_finished(&mut self) {
        let done = |s: &Session| s.info().exit == Some(0);
        while let Some(i) = self.sessions.iter().position(done) {
            self.close_session(i);
        }
    }

    /// Run a stopped leader or worker again. Other sessions are just closed.
    pub(super) fn reopen(&mut self, i: usize) {
        let name = self.sessions[i].leader.clone();
        let worker = self.sessions[i].worker.clone();
        self.close_session(i);
        if let Some(worker) = worker.and_then(|id| self.store.worker_by_id(&id).cloned()) {
            match self.open_worker(&worker) {
                Ok(()) => self.active = self.sessions.len() - 1,
                Err(e) => self.notice(&e),
            }
        }
        if let Some(name) = name {
            self.resume(&name);
        }
    }

    /// Close a stopped session. Its leader returns to the list of old leaders.
    pub(super) fn close_session(&mut self, i: usize) {
        let session = self.sessions.remove(i);
        if let Some(leader) = &session.leader {
            self.stop_waiting(leader);
        }
        if self.active >= i {
            self.active = self.active.saturating_sub(1);
        }
        self.show_home();
    }
}
