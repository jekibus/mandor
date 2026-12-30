//! Lets a worker go on with its next branch, when the leader asks.

use std::sync::mpsc::Sender;

use anyhow::{Result, bail};

use super::App;
use super::jobs::respond;
use crate::delivery;
use crate::ipc::Reply;
use crate::store::Worker;

impl App {
    /// Only changes the worker's own folder and loses nothing, so the user is not asked.
    pub(super) fn switch_branch(&mut self, w: Worker, branch: String, reply: Sender<Reply>) {
        if let Err(e) = self.may_switch(&w, &branch) {
            return respond(&reply, Err(e));
        }
        let (worker, name) = (w.clone(), branch.clone());
        let job = move || delivery::switch(&worker, &name);
        self.work(job, move |app, result| {
            let result = result.and_then(|text| {
                app.store.set_branch(&w.session_id, &branch)?;
                app.refresh_folders();
                Ok(text)
            });
            respond(&reply, result);
        });
    }

    fn may_switch(&self, w: &Worker, branch: &str) -> Result<()> {
        let mut waiting = self.inbox.iter().chain(self.checks.proposals());
        if waiting.any(|p| p.worker.session_id == w.session_id) {
            bail!("a proposal for this worker is still waiting for the user's decision");
        }
        let session = self.session_of(w).map(|i| &self.sessions[i]);
        if session.is_some_and(|s| s.alive() && s.attention) || self.working(w) {
            bail!("worker {} is still working, wait until it is done", w.name);
        }
        if w.earlier.iter().any(|b| b == branch) {
            return Ok(());
        }
        self.free_branch(&w.project, branch)
    }
}
