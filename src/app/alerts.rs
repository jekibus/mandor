//! When the user is told through a laptop notification.

use super::App;
use super::inbox::Proposal;
use super::summary::works;
use super::switch::leader_as_worker;
use crate::language::{say, t};
use crate::notifier;
use crate::notify::{self, Kind, Note, Place};

impl App {
    /// Put a proposal in the Inbox and tell the user.
    pub(super) fn add_proposal(&mut self, p: Proposal) {
        let kind = Kind::Proposal(p.title());
        let w = &p.worker;
        let leader = self.store.leader_title(&w.leader);
        let who = if w.name.is_empty() { &leader } else { &w.name };
        self.alerts.add(kind, &leader, who, Place::Inbox);
        self.inbox.push(p);
    }

    /// Open the place a notification refers to, if it was just clicked.
    fn follow_click(&mut self) {
        if self.alerts.place.is_none() || !notifier::clicked(self.store.base()) {
            return;
        }
        if let Some(place) = self.alerts.place.take() {
            self.go_to(place);
        }
    }

    pub(super) fn session_at(&self, place: &Place) -> Option<usize> {
        self.sessions.iter().position(|s| match place {
            Place::Inbox => false,
            Place::Leader(name) => s.leader.as_ref() == Some(name),
            Place::Worker(id) => s.worker.as_ref() == Some(id),
        })
    }

    pub(super) fn go_to(&mut self, place: Place) {
        match self.session_at(&place) {
            Some(i) => self.show_session(i),
            None if place == Place::Inbox => self.open_inbox(),
            None => {}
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
                body: t("Notifications are on.").into(),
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
        let working = self.any_work();
        self.awake.update(self.store.awake(), working);
    }

    fn any_work(&self) -> bool {
        let sessions = self.sessions.iter().any(|s| works(s) || s.checking);
        sessions || !self.git.running.is_empty()
    }

    /// Something would be lost by stopping now, also a program in a terminal.
    pub fn in_use(&self) -> bool {
        let mut terms = self.center.desks.values().flat_map(|d| d.terms());
        self.any_work() || self.awake.tasks > 0 || terms.any(|t| t.session.running())
    }

    /// The terminal reports that the user came or left.
    pub(super) fn focus(&mut self, here: bool) {
        self.alerts.focused = Some(here);
        if here {
            self.alerts.clear();
            self.phone.used();
        }
    }

    /// A terminal shows Mandor now, or none does. Whether the user looks at a new terminal is not
    /// known until it says so.
    pub fn watched(&mut self, here: bool) {
        self.alerts.focused = (!here).then_some(false);
        self.phone.watched(here);
        if here {
            self.alerts.clear();
            self.phone.used();
        }
    }

    /// News from a leader's Claude.
    pub(super) fn leader_heard(&mut self, leader: &str, event: &str, text: &str) {
        if event != "Notification" {
            self.questions_over(leader, "");
        }
        if event == "UserPromptSubmit" {
            self.plan_answered(leader);
        }
        let name = Some(leader);
        let mut sessions = self.sessions.iter_mut();
        if let Some(s) = sessions.find(|s| s.leader.as_deref() == name) {
            s.attention = matches!(event, "Notification" | "StopFailure");
            s.message = text.into();
            s.heard(event);
        }
        let place = Place::Leader(leader.into());
        let title = &self.store.leader_title(leader);
        match event {
            "Stop" => {
                self.finished(title, place.clone());
                self.phone_finished(leader);
                self.alerts.add(Kind::Done, title, title, place);
            }
            "StopFailure" => {
                self.add_news(say!("{} stopped by an error", title), true, place.clone());
                let account = self.store.leader_account(leader).unwrap_or_default();
                if !self.failed(leader_as_worker(leader), &account, text) {
                    self.alerts.add(Kind::Question, title, title, place);
                }
            }
            "Notification" => self.alerts.add(Kind::Question, title, title, place),
            _ => {}
        }
    }
}
