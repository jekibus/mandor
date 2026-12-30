//! Reopening and deleting old workers.

use anyhow::{anyhow, bail};

use super::{App, Popup};
use crate::claude;
use crate::cleanup::{self, State};
use crate::manager::{Manager, Outcome};
use crate::process::stop_owner;
use crate::store::Worker;
use crate::view::Buttons;

impl App {
    pub(super) fn open_manager(&mut self) {
        let workers = self.store.all_workers().to_vec();
        for w in workers.clone() {
            let id = w.session_id.clone();
            let job = move || State::read(&w).map_or_else(|e| format!("{e:#}"), |s| s.text());
            self.work(job, move |app, state| {
                for popup in &mut app.popups {
                    if let Popup::Workers(manager) = popup {
                        let mut rows = manager.rows.iter_mut();
                        if let Some(row) = rows.find(|r| r.worker.session_id == id) {
                            row.state = state.clone();
                        }
                    }
                }
            });
        }
        self.popups.push(Popup::Workers(Manager::new(workers)));
    }

    pub(super) fn alive_workers(&self) -> Vec<String> {
        let alive = self.sessions.iter().filter(|s| s.alive());
        alive.filter_map(|s| s.worker.clone()).collect()
    }

    pub(super) fn managed(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Stay => {}
            Outcome::Close => self.close_popup(),
            Outcome::Open(worker) => match self.open_worker(&worker) {
                Ok(()) => {
                    self.active = self.session_of(&worker).unwrap_or(self.active);
                    self.popups.clear();
                }
                Err(e) => self.notice(&e),
            },
            // Counted again first, so that the warning matches the current state.
            Outcome::Delete(worker) => {
                let w = worker.clone();
                self.work(
                    move || State::read(&w),
                    move |app, state| match state {
                        Ok(state) => {
                            let asked =
                                Popup::DeleteWorker(Box::new((worker, state)), Buttons::default());
                            let open = app.popups.last();
                            if matches!(open, Some(Popup::Workers(_))) {
                                app.popups.push(asked);
                            }
                        }
                        Err(e) => app.notice(&e),
                    },
                );
            }
        }
    }

    pub(super) fn delete_worker(&mut self, worker: Worker, seen: State) {
        let session = self.session_of(&worker);
        if let Some(i) = session {
            self.sessions[i].stop();
            self.close_session(i);
        }
        // Its terminals are in the folder that will be deleted.
        // Unsaved text is only dropped after the deletion succeeds.
        let key = format!("worker {}", worker.session_id);
        self.flush();
        self.center.desks.remove(&key);
        let w = worker.clone();
        let tracker = self.checks.tracker.clone();
        let home = self.store.home().to_path_buf();
        let job = move || {
            let left = tracker.map_or(0, |t| stop_owner(&t, &w.session_id));
            if left > 0 {
                bail!("{left} programs of this worker cannot be stopped");
            }
            // Looked up while the folder still exists.
            let traces = claude::traces(&home, &w.worktree, &w.session_id);
            let text = cleanup::remove(&w, &seen)?;
            let left = claude::erase(&traces);
            Ok((text, left.first().map(|path| path.display().to_string())))
        };
        self.work(job, move |app, result| {
            let result = result.and_then(|(text, left)| {
                app.store.forget_worker(&worker.session_id)?;
                Ok((text, left))
            });
            match result {
                Ok((text, left)) => {
                    let id = &worker.session_id;
                    app.forget_drafts(&key);
                    app.inbox.retain(|p| &p.worker.session_id != id);
                    app.cancel_check(id);
                    app.tell(&worker, format!("Deleted by the user. {text}"));
                    for popup in &mut app.popups {
                        if let Popup::Workers(manager) = popup {
                            manager.rows.retain(|r| &r.worker.session_id != id);
                        }
                    }
                    if let Some(path) = left {
                        app.notice(&anyhow!("The worker is deleted, but this is left: {path}"));
                    }
                }
                Err(e) => app.notice(&e),
            }
        });
    }
}

/// Text of the confirmation: what is lost and what stays.
pub fn warning(state: &State, alive: bool, unsaved: usize) -> String {
    let mut text = String::new();
    if alive {
        text += "The worker is still running and will be stopped. ";
    }
    if state.changed > 0 {
        text += &format!("Uncommitted files that will be LOST: {}. ", state.changed);
    }
    if unsaved > 0 {
        text += &format!("Unsaved files that will be LOST: {unsaved}. ");
    }
    if state.unsent > 0 {
        let (count, kept) = (state.unsent, state.kept.join(", "));
        text += &format!("Unpushed commits: {count}, kept on branch {kept}.");
    }
    if text.is_empty() {
        text = "All work is already saved elsewhere.".into();
    }
    text = text.trim().into();
    text += "\nIts Claude conversation is deleted too.";
    text
}
