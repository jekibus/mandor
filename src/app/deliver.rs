//! Commit, push, and PR proposals from the leader.

use std::sync::mpsc::Sender;

use anyhow::{Result, bail};

use super::App;
use super::inbox::{Proposal, Step};
use super::jobs::respond;
use crate::command::Command;
use crate::delivery;
use crate::ipc::Reply;
use crate::store::Worker;

impl App {
    /// Commit, push, and PR. Checked in another thread, then sent to the Inbox.
    pub(super) fn propose_delivery(&mut self, w: Worker, command: Command, reply: Sender<Reply>) {
        // One that is still being checked is always newer than those already in the Inbox.
        let waiting = self.inbox.iter().chain(self.checks.proposals());
        let last = waiting
            .filter(|p| p.worker.session_id == w.session_id)
            .last();
        let after = match (last.map(|p| &p.step), &command) {
            (Some(Step::Commit(c)), Command::Commit { .. }) => Some(c.id.clone()),
            (Some(_), _) => {
                let text =
                    "another proposal for this worker is still waiting for the user's decision";
                return respond(&reply, Err(anyhow::anyhow!(text)));
            }
            (None, _) => None,
        };
        let skip = matches!(&command, Command::Commit { skip: true, .. });
        let read = self.github.source.head;
        let job = move || {
            let (step, text) = match command {
                Command::Commit { message, files, .. } => {
                    let after = after.as_deref();
                    let commit = delivery::prepare(&w.worktree, &message, &files, after)?;
                    let diff = delivery::show(&w.worktree, &commit)?;
                    (
                        Step::Commit(commit),
                        format!("{}\n\n{diff}", message.trim()),
                    )
                }
                Command::Push(_) => {
                    // The PR may have been merged since the worker started.
                    if let Some(pr) = &w.pr {
                        read(&w.project, pr.number)?;
                    }
                    let (id, text) = delivery::prepare_push(&w)?;
                    (Step::Push(id), text)
                }
                Command::Sync(_) => (Step::Sync, delivery::prepare_sync(&w)?),
                Command::Pr { .. } if w.pr.is_some() => bail!("this worker already has a PR"),
                Command::Pr { title, body, .. } => {
                    let text = format!("{title}\n\n{body}");
                    (Step::Pr(title), text)
                }
                _ => bail!("unknown command"),
            };
            Ok(Proposal {
                at: crate::text::now(),
                worker: w,
                step,
                note: String::new(),
                text,
            })
        };
        self.work(job, move |app, result: Result<Proposal>| {
            let result = result.and_then(|p| {
                if matches!(p.step, Step::Commit(_)) {
                    return app.check_commit(p, skip);
                }
                let text = format!(
                    "Proposal ({}) is waiting for the user's approval.",
                    p.title()
                );
                app.add_proposal(p);
                Ok(text)
            });
            respond(&reply, result);
        });
    }

    /// PR status is only read, so it does not go through the Inbox.
    pub(super) fn read_pr(&self, w: Worker, reply: Sender<Reply>) {
        let job = move || delivery::pr_status(&w);
        self.work(job, move |_, result| respond(&reply, result));
    }
}
