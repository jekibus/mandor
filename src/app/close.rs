//! Closing a session that is still open, with [CLOSE] in the left column.

use anyhow::anyhow;

use super::center::key;
use super::{App, Popup};
use crate::language::{say, t};
use crate::process::{stop_all, tree};
use crate::view::Buttons;

impl App {
    /// A stopped session is closed right away. One that is still open is confirmed first.
    pub(super) fn ask_close_session(&mut self, i: usize) {
        match self.sessions.get(i) {
            Some(s) if s.alive() => {
                let asked = Popup::CloseSession(key(s), Buttons::default());
                self.popups.push(asked);
            }
            Some(_) => self.close_session(i),
            None => {}
        }
    }

    /// Title and text of the question.
    pub(super) fn close_question(&self, wanted: &str) -> (String, String) {
        let Some(s) = self.sessions.iter().find(|s| key(s) == wanted) else {
            return (
                t(" Close session? ").into(),
                t("It has already stopped.").into(),
            );
        };
        let mut lines = Vec::new();
        if s.busy() {
            lines.push(t("Claude is still working and will be cut off.").to_string());
        }
        if s.leader.is_some() || s.worker.is_some() {
            lines.push(t("Its conversation is saved.").into());
        }
        if let Some(leader) = &s.leader {
            lines.push(t("Open it again from PAST LEADERS.").into());
            let mut all = self.store.workers(leader);
            all.retain(|w| self.session_of(w).is_some_and(|i| self.sessions[i].alive()));
            if !all.is_empty() {
                lines.push(say!("Workers that keep running: {}.", all.len()));
                lines.push(t("It reads their results once it is open again.").into());
            }
        }
        if s.worker.is_some() {
            lines.push(t("Open it again below its leader, or with [F7 WORKER].").into());
        }
        let runs = self.runs_of(wanted);
        if !runs.is_empty() {
            let names: Vec<_> = runs.into_iter().map(|(_, name)| name).collect();
            lines.push(say!("Its commands that stop too: {}.", names.join(", ")));
        }
        let terminals = self.terminals_of(wanted);
        if terminals > 0 {
            lines.push(say!("Its terminals that keep running: {}.", terminals));
        }
        (say!(" Close {}? ", s.name), lines.join("\n"))
    }

    /// Stop Claude and everything it started. Terminals of the user are left alone.
    pub(super) fn close_open_session(&mut self, wanted: &str) {
        let Some(i) = self.sessions.iter().position(|s| key(s) == wanted) else {
            return;
        };
        let (name, pid) = (self.sessions[i].name.clone(), self.sessions[i].pid);
        let worker = self.sessions[i].worker.clone();
        // Looked up while Claude still runs, because its programs lose their parent after that.
        let all = pid.map(tree).unwrap_or_default();
        self.sessions[i].stop();
        self.close_session(i);
        self.work(
            move || stop_all(&all),
            move |app, left| {
                if left > 0 {
                    app.notice(&anyhow!("{left} programs of {name} cannot be stopped"));
                }
            },
        );
        let worker = worker.and_then(|id| self.store.worker_by_id(&id).cloned());
        if let Some(worker) = worker {
            let text = "The user closed this session. Its files are kept.";
            self.tell(&worker, text.into());
        }
    }
}
