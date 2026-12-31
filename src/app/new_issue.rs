//! Proposals for a new GitHub issue. It is visible to others, so the user approves it first.

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use anyhow::{Result, bail};

use super::App;
use super::inbox::{Proposal, Step};
use super::jobs::respond;
use crate::github::{Draft, Ready};
use crate::ipc::Reply;
use crate::store::Worker;

impl App {
    /// Only for the leader's own projects. Labels and board are checked before the user sees it.
    pub(super) fn propose_issue(
        &mut self,
        leader: &str,
        project: &str,
        draft: Draft,
        reply: Sender<Reply>,
    ) {
        let path = match self.store.project_path(leader, project) {
            Ok(path) => path,
            Err(e) => return respond(&reply, Err(e)),
        };
        let prepare = self.github.source.prepare;
        let (folder, leader) = (path.clone(), leader.to_string());
        let job = move || prepare(&folder, &draft);
        self.work(job, move |app, result| {
            let result = result.and_then(|ready| app.add_issue_proposal(leader, path, ready));
            respond(&reply, result);
        });
    }

    fn add_issue_proposal(
        &mut self,
        leader: String,
        project: PathBuf,
        ready: Ready,
    ) -> Result<String> {
        let title = &ready.draft.title;
        let twin = |p: &Proposal| matches!(&p.step, Step::Issue(r) if r.url == ready.url && r.draft.title == *title);
        if self.inbox.iter().any(twin) {
            bail!("an issue with this title is already waiting for the user's approval");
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
            note: ready.note(),
            text: format!("{title}\n\n{}", ready.draft.body),
            step: Step::Issue(Box::new(ready)),
        });
        Ok("The new issue is waiting for the user's approval. It does not exist yet.".into())
    }
}
