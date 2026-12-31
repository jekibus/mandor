//! Proposals to change GitHub, and pictures of issues for the leader.

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use anyhow::{Result, bail};

use super::App;
use super::inbox::{Proposal, Step};
use super::jobs::respond;
use crate::github::{self, Change, Planned};
use crate::ipc::Reply;
use crate::store::Worker;

impl App {
    /// Only for the leader's own projects. Checked against GitHub before the user sees it.
    pub(super) fn propose_change(
        &mut self,
        leader: &str,
        project: &str,
        change: Change,
        reply: Sender<Reply>,
    ) {
        let path = match self.store.project_path(leader, project) {
            Ok(path) => path,
            Err(e) => return respond(&reply, Err(e)),
        };
        let plan = self.github.source.plan;
        let (folder, leader) = (path.clone(), leader.to_string());
        let job = move || plan(&folder, &change);
        self.work(job, move |app, result| {
            let result = result.and_then(|planned| app.add_change(leader, path, planned));
            respond(&reply, result);
        });
    }

    fn add_change(&mut self, leader: String, project: PathBuf, planned: Planned) -> Result<String> {
        let twin = |p: &Proposal| match &p.step {
            Step::Change(old) => old.repo == planned.repo && old.change == planned.change,
            _ => false,
        };
        if self.inbox.iter().any(twin) {
            bail!("the same change is already waiting for the user's approval");
        }
        self.add_proposal(Proposal {
            leader: String::new(),
            at: crate::text::now(),
            // Does not belong to any worker.
            worker: Worker {
                leader,
                project,
                ..Worker::default()
            },
            note: planned.note.clone(),
            text: planned.text.clone(),
            step: Step::Change(Box::new(planned)),
        });
        Ok("The change is waiting for the user's approval. Nothing is changed yet.".into())
    }

    /// Saves the pictures where the leader can read them, but not write.
    pub(super) fn images(&self, leader: &str, project: &str, number: u64, reply: Sender<Reply>) {
        let path = match self.store.project_path(leader, project) {
            Ok(path) => path,
            Err(e) => return respond(&reply, Err(e)),
        };
        let name = path.file_name().unwrap_or_default().to_owned();
        let folder = self.store.images_dir(leader).join(name);
        let job = move || github::images(&path, number, &folder);
        self.work(job, move |_, result| respond(&reply, result));
    }
}
