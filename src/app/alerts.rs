//! When the user is told through a laptop notification.

use super::App;
use super::inbox::Proposal;
use super::switch::leader_as_worker;
use crate::notifier;
use crate::notify::{self, Kind, Note, Place};
use crate::session::Session;

impl App {
    /// Put a proposal in the Inbox and tell the user.
    pub(super) fn add_proposal(&mut self, p: Proposal) {
        let kind = Kind::Proposal(p.title());
        let w = &p.worker;
        let who = if w.name.is_empty() {
            &w.leader
        } else {
            &w.name
        };
        self.alerts.add(kind, &w.leader, who, Place::Inbox);
        self.inbox.push(p);
    }

    /// Open the place a notification refers to, if it was just clicked.
    fn follow_click(&mut self) {
        if self.alerts.place.is_none() || !notifier::clicked(self.store.base()) {
            return;
        }
        let session = match self.alerts.place.take() {
            None => return,
            Some(Place::Inbox) => return self.open_inbox(),
            Some(Place::Leader(name)) => {
                let mut all = self.sessions.iter();
                all.position(|s| s.leader.as_ref() == Some(&name))
            }
            Some(Place::Worker(id)) => {
                let mut all = self.sessions.iter();
                all.position(|s| s.worker.as_ref() == Some(&id))
            }
        };
        if let Some(i) = session {
            self.show_session(i);
        }
    }

    /// Called on every draw.
    pub(super) fn send_alerts(&mut self) {
        self.follow_click();
        let Some(note) = self.alerts.due() else {
            return;
        };
        if !self.store.muted() {
            self.alerts.place = note.place.clone();
            self.send_note(note, self.alerts.focused.is_none());
        }
    }

    fn send_note(&self, note: Note, check: bool) {
        // Absent in UI tests, so that tests do not show notifications.
        if self.store.link.is_none() {
            return;
        }
        let base = self.store.base().to_path_buf();
        let job = move || {
            if !(check && notify::terminal_in_front()) {
                notify::send(&base, &note);
            }
        };
        self.work(job, |_, ()| {});
    }

    /// The F8 button. When turned on, send a sample right away to show that it works.
    pub(super) fn toggle_alerts(&mut self) {
        let muted = !self.store.muted();
        if let Err(e) = self.store.set_muted(muted) {
            return self.notice(&e);
        }
        if !muted {
            let note = Note {
                title: "Mandor".into(),
                body: "Notifications are on.".into(),
                place: None,
            };
            self.send_note(note, false);
        }
    }

    /// The [AWAKE] button.
    pub(super) fn toggle_awake(&mut self) {
        let awake = !self.store.awake();
        if let Err(e) = self.store.set_awake(awake) {
            self.notice(&e);
        }
    }

    /// Waiting for the user is no reason to stay awake.
    pub(super) fn keep_awake(&mut self) {
        let works = |s: &Session| s.working() == Some(true) && !s.attention;
        let working = self.sessions.iter().any(|s| works(s) || s.checking);
        let working = working || !self.git.running.is_empty();
        self.awake.update(self.store.awake(), working);
    }

    /// The terminal reports that the user came or left.
    pub(super) fn focus(&mut self, here: bool) {
        self.alerts.focused = Some(here);
        if here {
            self.alerts.clear();
        }
    }

    /// News from a leader's Claude.
    pub(super) fn leader_heard(&mut self, leader: &str, event: &str, text: &str) {
        let name = Some(leader);
        let mut sessions = self.sessions.iter_mut();
        if let Some(s) = sessions.find(|s| s.leader.as_deref() == name) {
            s.attention = matches!(event, "Notification" | "StopFailure");
            s.message = text.into();
            s.heard(event);
        }
        let place = Place::Leader(leader.into());
        match event {
            "Stop" => self.alerts.add(Kind::Done, leader, leader, place),
            "StopFailure" => {
                let account = self.store.leader_account(leader).unwrap_or_default();
                if !self.failed(leader_as_worker(leader), &account, text) {
                    self.alerts.add(Kind::Question, leader, leader, place);
                }
            }
            "Notification" => self.alerts.add(Kind::Question, leader, leader, place),
            _ => {}
        }
    }
}
