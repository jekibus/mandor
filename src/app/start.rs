//! Starting workers, including those that continue the branch of an existing PR.

use std::path::Path;
use std::sync::mpsc::Sender;

use anyhow::{Result, bail};

use super::App;
use super::inbox::{Proposal, Step};
use super::jobs::respond;
use crate::github::Head;
use crate::ipc::Reply;
use crate::store::{Pr, Task, Worker};
use crate::worker;

/// What the user reads before approving.
fn note(head: &Head) -> String {
    let mut text = format!("PR #{} by {}: {}", head.number, head.author, head.title);
    if !head.mine {
        text += &format!(
            "\n!! This PR belongs to {}. Pushes you approve later go to their branch.",
            head.author
        );
    }
    text
}

impl App {
    /// Only one worker may hold a branch, so that pushes do not race each other.
    fn free_branch(&self, project: &Path, branch: &str) -> Result<()> {
        let proposed = self.inbox.iter().map(|p| &p.worker);
        let mut all = self.store.all_workers().iter().chain(proposed);
        match all.find(|w| w.project == project && w.remote_branch() == branch) {
            Some(w) => bail!(
                "worker {} of leader {} already has branch {branch}, use `worker send` instead",
                w.name,
                w.leader
            ),
            None => Ok(()),
        }
    }

    /// PR status is read in another thread, then the proposal enters the Inbox.
    pub(super) fn propose_continue(
        &mut self,
        leader: &str,
        task: Task,
        number: u64,
        reply: Sender<Reply>,
    ) {
        let project = match self.check_worker(leader, &task) {
            Ok(worker) => worker.project,
            Err(e) => return respond(&reply, Err(e)),
        };
        let read = self.github.source.head;
        let leader = leader.to_string();
        let job = move || read(&project, number);
        self.work(job, move |app, head| {
            let result = head.and_then(|head| {
                let worker = app.check_worker(&leader, &task)?;
                app.free_branch(&worker.project, &head.branch)?;
                let text = format!("Worker {} is waiting for the user's approval.", worker.name);
                let note = note(&head);
                app.add_proposal(Proposal {
                    at: crate::text::now(),
                    worker: Worker {
                        base: Some(head.base),
                        pr: Some(Pr {
                            number,
                            branch: head.branch,
                        }),
                        ..worker
                    },
                    step: Step::Continue,
                    note,
                    text: task.prompt,
                });
                Ok(text)
            });
            respond(&reply, result);
        });
    }

    /// Create the worktree and its session, after the user approves.
    pub(super) fn start_worker(
        &mut self,
        worker: Worker,
        prompt: String,
        done: impl FnOnce(&mut App, Result<String>) + Send + 'static,
    ) {
        let w = worker.clone();
        let job = move || {
            let repo = worker::repo(&w.project)?;
            worker::create_worktree(&repo, &w)?;
            // The worktree exists by now, so the worker is started even if this fails.
            let note = worker::packages::prepare(&repo.root, &w.worktree);
            Ok(note.unwrap_or_else(|e| format!("Packages could not be prepared: {e:#}")))
        };
        self.work(job, move |app, result| {
            let opened = result.and_then(|note: String| {
                let prompt = match note.as_str() {
                    "" => prompt,
                    note => format!("{prompt}\n\nNote from Mandor: {note}"),
                };
                let spec = app.store.new_worker(worker, &prompt)?;
                app.open_behind(&spec)?;
                Ok(format!("The worker has started. {note}").trim().to_string())
            });
            done(app, opened);
        });
    }
}
