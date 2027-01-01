//! Starting workers, including those that continue the branch of an existing PR.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::mpsc::Sender;

use anyhow::{Result, bail};

use super::board::reminder;
use super::inbox::{Proposal, Step};
use super::jobs::respond;
use super::{App, Popup};
use crate::bases::Bases;
use crate::github::Head;
use crate::ipc::Reply;
use crate::language::say;
use crate::store::{Issues, Pr, Task, Worker};
use crate::worker;

/// What the user reads before approving.
fn note(head: &Head) -> String {
    let mut text = say!("PR #{} by {}: {}", head.number, head.author, head.title);
    if !head.mine {
        text += &say!(
            "\n!! This PR belongs to {}. Pushes you approve later go to their branch.",
            head.author
        );
    }
    text
}

impl App {
    pub(super) fn check_worker(&self, leader: &str, task: &Task) -> Result<Worker> {
        let open = self.open_workers(leader);
        let worker = self.store.check_task(leader, task, &open)?;
        if open.iter().any(|w| w.worktree == worker.worktree) {
            bail!("worker {} is already proposed", worker.name);
        }
        Ok(worker)
    }

    /// The branch list is fetched in another thread, then the proposal enters the Inbox.
    pub(super) fn propose_worker(&mut self, leader: &str, task: Task, reply: Sender<Reply>) {
        if let Some(number) = task.pr {
            return self.propose_continue(leader, task, number, reply);
        }
        self.propose_new(leader, task, move |_, result| respond(&reply, result));
    }

    /// If the project folder has no git, the user is asked about that first.
    fn propose_new(
        &mut self,
        leader: &str,
        task: Task,
        done: impl FnOnce(&mut App, Result<String>) + Send + 'static,
    ) {
        let worker = match self.check_worker(leader, &task) {
            Ok(worker) => worker,
            Err(e) => return done(self, Err(e)),
        };
        let project = worker.project;
        let issues_here = worker.issues.is_some_and(|i| i.project == project);
        let last = self.store.last_base(&project);
        let wanted = task.base.clone();
        let job = move || match worker::init::question(&project)? {
            Some(question) => Ok((question, None)),
            None => {
                let root = worker::repo(&project)?.root;
                let bases = Bases::load(&root, wanted.as_deref(), last.as_deref())?;
                if bases.local && issues_here {
                    bail!(
                        "this project is not on GitHub, so it has no issues. Name the project that \
has them with --issue-project <folder>, or use --issue none"
                    );
                }
                Ok((String::new(), Some(bases)))
            }
        };
        let leader = leader.to_string();
        self.work(job, move |app, found: Result<_>| {
            // Checked again, because another proposal may have arrived first.
            let result = found.and_then(|(question, bases)| {
                let worker = app.check_worker(&leader, &task)?;
                let name = worker.name.clone();
                let note = worker.issues.as_ref().map(Issues::text).unwrap_or_default();
                let (step, text, news) = match bases {
                    Some(bases) => (
                        Step::New(bases),
                        task.prompt,
                        format!("Worker {name} is waiting for the user's approval."),
                    ),
                    None => (
                        Step::Git(task),
                        question,
                        format!(
                            "The project folder has no usable git yet. The user is asked in the \
Inbox to create it. If they agree, Mandor proposes worker {name} by itself, so do not propose it again."
                        ),
                    ),
                };
                app.add_proposal(Proposal {
                    leader: String::new(),
                    at: crate::text::now(),
                    worker,
                    step,
                    note,
                    text,
                });
                Ok(news)
            });
            done(app, result);
        });
    }

    /// Create git after the user agreed, then propose every worker that was waiting for it.
    pub(super) fn create_git(
        &mut self,
        w: Worker,
        task: Task,
        done: impl FnOnce(&mut App, Result<String>) + Send + 'static,
    ) {
        let project = w.project.clone();
        self.work(
            move || worker::init::create(&project),
            move |app, result| {
                if let Err(e) = result {
                    return done(app, Err(e));
                }
                done(app, Ok("The project folder has git now.".into()));
                let mut ready = vec![(w.clone(), task)];
                let same = |p: &Proposal| p.creates_git() && p.worker.project == w.project;
                if app.inbox.first().is_some_and(same) {
                    // Its dialog would suddenly show another proposal.
                    app.popups.retain(|p| !matches!(p, Popup::Inbox(_)));
                }
                let all = std::mem::take(&mut app.inbox);
                for p in all {
                    match p.step {
                        Step::Git(task) if p.worker.project == w.project => {
                            ready.push((p.worker, task));
                        }
                        _ => app.inbox.push(p),
                    }
                }
                app.propose_in_order(ready.into());
            },
        );
    }

    /// One after another, so that the Inbox keeps the leader's order.
    fn propose_in_order(&mut self, mut ready: VecDeque<(Worker, Task)>) {
        let Some((w, task)) = ready.pop_front() else {
            return;
        };
        let leader = w.leader.clone();
        self.propose_new(&leader, task, move |app, result| {
            let text = result.unwrap_or_else(|e| {
                app.notice(&e);
                format!("The worker could not be proposed: {e:#}")
            });
            app.tell(&w, text);
            app.propose_in_order(ready);
        });
    }

    /// Only one worker may hold a branch, so that pushes do not race each other.
    pub(super) fn free_branch(&self, project: &Path, branch: &str) -> Result<()> {
        let proposed = self.inbox.iter().map(|p| &p.worker);
        let mut all = self.store.all_workers().iter().chain(proposed);
        match all.find(|w| w.project == project && w.holds(branch)) {
            Some(w) => bail!(
                "worker {} of leader {} already has branch {branch}, use `worker send` instead",
                w.name,
                self.store.leader_title(&w.leader)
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
                    leader: String::new(),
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
        let reminder = reminder(&worker);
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
                Ok(format!("The worker has started. {reminder} {note}")
                    .trim()
                    .to_string())
            });
            done(app, opened);
        });
    }
}
