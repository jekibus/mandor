//! Proposals waiting for the user's decision, and what happens once approved.

use std::sync::mpsc::Sender;

use anyhow::{Result, bail};

use super::jobs::respond;
use super::{App, Popup};
use crate::bases::Bases;
use crate::delivery::{self, Bundle, Commit};
use crate::inbox::InboxPopup;
use crate::ipc::Reply;
use crate::store::{Task, Worker};
use crate::worker;

pub enum Step {
    New(Bases),
    /// Continue an existing PR.
    Continue,
    /// The project's check command. Empty turns it off.
    Check(Option<String>),
    Commit(Commit),
    /// Several commits, the push, and the PR, approved once.
    Deliver(Bundle),
    /// Move to the account in `worker.account`. `stopped`: it stopped at the usage limit.
    Switch {
        stopped: bool,
    },
    Sync,
    /// The commits that will be sent.
    Push(String),
    /// PR title. The body is in `Proposal::text`.
    Pr(String),
}

pub struct Proposal {
    pub worker: Worker,
    pub step: Step,
    /// A note from Mandor, always above `text`.
    pub note: String,
    /// When it was proposed, in seconds since 1970.
    pub at: u64,
    /// What the user reads: the task, diff, commit list, or PR body.
    pub text: String,
}

impl Proposal {
    /// This proposal opens a new worker, so its account can still be chosen.
    pub fn starts_worker(&self) -> bool {
        matches!(self.step, Step::New(_) | Step::Continue)
    }

    /// Worker name, or the leader if it is not from a worker.
    pub fn owner(&self) -> &str {
        match self.worker.name.as_str() {
            "" => &self.worker.leader,
            name => name,
        }
    }

    pub fn switches(&self) -> bool {
        matches!(self.step, Step::Switch { .. })
    }

    /// About the leader itself, so there is no worker to report on.
    pub fn about_leader(&self) -> bool {
        self.switches() && self.worker.name.is_empty()
    }

    pub fn bases(&self) -> Option<&Bases> {
        match &self.step {
            Step::New(bases) => Some(bases),
            _ => None,
        }
    }

    /// What the Inbox shows.
    pub fn shown(&self) -> String {
        match self.note.as_str() {
            "" => self.text.clone(),
            note => format!("{note}\n\n{}", self.text),
        }
    }

    /// The last commit in this proposal. It holds everything the earlier ones do.
    pub fn commit(&self) -> Option<&Commit> {
        match &self.step {
            Step::Commit(commit) => Some(commit),
            Step::Deliver(bundle) => bundle.commits.last(),
            _ => None,
        }
    }

    pub fn title(&self) -> &'static str {
        match &self.step {
            Step::New(_) => "new worker",
            Step::Continue => "worker for a PR",
            Step::Switch { .. } => "switch account",
            Step::Check(_) => "check before commits",
            Step::Commit(_) => "commit",
            Step::Deliver(bundle) => bundle.title(),
            Step::Sync => "merge base branch",
            Step::Push(_) => "push",
            Step::Pr(_) => "new PR",
        }
    }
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
        let project = match self.check_worker(leader, &task) {
            Ok(worker) => worker.project,
            Err(e) => return respond(&reply, Err(e)),
        };
        let last = self.store.last_base(&project);
        let wanted = task.base.clone();
        let job = move || {
            let root = worker::repo(&project)?.root;
            Bases::load(&root, wanted.as_deref(), last.as_deref())
        };
        let leader = leader.to_string();
        self.work(job, move |app, bases| {
            // Checked again, because another proposal may have arrived first.
            let result = bases.and_then(|bases| {
                let worker = app.check_worker(&leader, &task)?;
                let text = format!("Worker {} is waiting for the user's approval.", worker.name);
                app.add_proposal(Proposal {
                    at: crate::text::now(),
                    worker,
                    step: Step::New(bases),
                    note: String::new(),
                    text: task.prompt,
                });
                Ok(text)
            });
            respond(&reply, result);
        });
    }

    pub(super) fn open_inbox(&mut self) {
        let shown = self.popups.iter().any(|p| matches!(p, Popup::Inbox(_)));
        if !shown && !self.inbox.is_empty() {
            self.popups.push(Popup::Inbox(InboxPopup::default()));
        }
    }

    /// Change the base branch of the top worker proposal.
    pub(super) fn pick_base(&mut self, name: String) {
        if let Some(Step::New(bases)) = self.inbox.first_mut().map(|p| &mut p.step) {
            bases.selected = name;
        }
    }

    /// The user's decision on the top proposal.
    pub(super) fn decide(&mut self, approved: bool) {
        self.close_popup();
        if self.inbox.is_empty() {
            return;
        }
        let proposal = self.inbox.remove(0);
        if approved {
            return self.carry_out(proposal);
        }
        let text = format!("The user rejected the proposal ({}).", proposal.title());
        self.drop_later_commits(&proposal);
        if !proposal.about_leader() {
            self.tell(&proposal.worker, text);
        }
    }

    /// Later commits build on the rejected or failed one, so they are cancelled too.
    fn drop_later_commits(&mut self, proposal: &Proposal) {
        if matches!(proposal.step, Step::Commit(_)) {
            let id = &proposal.worker.session_id;
            self.inbox.retain(|p| &p.worker.session_id != id);
            self.cancel_check(id);
        }
    }

    fn carry_out(&mut self, p: Proposal) {
        let title = p.title();
        let quiet = p.about_leader();
        let w = p.worker.clone();
        let done = move |app: &mut App, result: Result<String>| {
            let text = match result {
                Ok(text) => format!("Proposal ({title}) approved. {text}"),
                Err(e) => {
                    app.notice(&e);
                    format!("Proposal ({title}) approved, but it failed: {e:#}")
                }
            };
            if !quiet {
                app.tell(&w, text);
            }
        };
        let w = p.worker.clone();
        match p.step {
            // Done directly, so that commits approved in order are added in order.
            Step::Commit(ref commit) => {
                let result = delivery::commit(&w, commit);
                if result.is_err() {
                    self.drop_later_commits(&p);
                }
                done(self, result.map(|()| "The commit is on the branch.".into()));
            }
            Step::Deliver(bundle) => match bundle.commit(&w) {
                Ok(()) => self.work(move || bundle.send(&w), done),
                Err(e) => done(self, Err(e)),
            },
            Step::New(bases) => {
                let mut worker = p.worker;
                worker.base = Some(bases.selected);
                worker.local = bases.local;
                self.start_worker(worker, p.text, done);
            }
            Step::Switch { stopped } => self.switch(w, stopped, done),
            Step::Check(command) => {
                let result = self.store.set_check(&w.project, command);
                done(self, result.map(|()| "The setting is saved.".into()));
            }
            Step::Continue => self.start_worker(p.worker, p.text, done),
            Step::Sync => self.work(move || delivery::sync(&w), done),
            Step::Push(id) => {
                let job = move || delivery::push(&w, &id).map(|()| "Pushed.".into());
                self.work(job, done);
            }
            Step::Pr(title) => {
                let body = p.text[title.len()..].trim().to_string();
                self.work(move || delivery::create_pr(&w, &title, &body), done);
            }
        }
    }
}
