//! Proposals waiting for the user's decision, and what happens once approved.

use anyhow::Result;

use super::{App, Popup};
use crate::bases::Bases;
use crate::delivery::{self, Bundle, Commit};
use crate::github::{Kind, Planned, Ready};
use crate::inbox::InboxPopup;
use crate::language::{en, say, t};
use crate::notify::Place;
use crate::run::Run;
use crate::store::{Task, Worker};

pub enum Step {
    New(Bases),
    /// Create git in the project folder first, then propose this worker.
    Git(Task),
    /// Continue an existing PR.
    Continue,
    /// The project's check command. Empty turns it off.
    Check(Option<String>),
    /// Add or replace a command that leaders may run.
    SetRun(Run),
    /// Remove the command with this name.
    RunOff(String),
    /// Run it once, because it asks every time.
    StartRun(Run),
    Commit(Commit),
    /// Several commits, the push, and the PR, approved once.
    Deliver(Bundle),
    /// Move to the account in `worker.account`, because it stopped at the usage limit.
    Switch,
    Sync,
    /// The commits that will be sent.
    Push(String),
    /// A new GitHub issue.
    Issue(Box<Ready>),
    /// Something else on GitHub, such as an edit or a comment.
    Change(Box<Planned>),
    /// PR title. The body is in `Proposal::text`.
    Pr(String),
}

impl Step {
    pub fn run_name(&self) -> Option<&str> {
        match self {
            Self::SetRun(run) | Self::StartRun(run) => Some(&run.name),
            Self::RunOff(name) => Some(name),
            _ => None,
        }
    }

    /// The worker that a new command is only for.
    pub fn run_worker(&self) -> Option<&String> {
        match self {
            Self::SetRun(run) => run.worker.as_ref(),
            _ => None,
        }
    }
}

pub struct Proposal {
    pub worker: Worker,
    /// The name the user sees for its leader. Filled in before it is shown.
    pub leader: String,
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

    /// The project folder has no git yet, so its worker is proposed after this.
    pub fn creates_git(&self) -> bool {
        matches!(self.step, Step::Git(_))
    }

    /// Worker name, or the leader if it is not from a worker.
    pub fn owner(&self) -> &str {
        match self.worker.name.as_str() {
            "" => &self.leader,
            name => name,
        }
    }

    /// What it is called in a list.
    pub fn label(&self) -> &str {
        match &self.step {
            Step::Issue(ready) => &ready.draft.title,
            Step::Change(planned) => &planned.label,
            step if step.run_name().is_some() => step.run_name().unwrap_or_default(),
            _ => self.owner(),
        }
    }

    pub fn switches(&self) -> bool {
        matches!(self.step, Step::Switch)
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
            Step::New(_) => en("new worker"),
            Step::Git(_) => en("create git"),
            Step::Continue => en("worker for a PR"),
            Step::Switch => en("switch account"),
            Step::Check(_) => en("check before commits"),
            Step::SetRun(_) => en("add a command"),
            Step::RunOff(_) => en("remove a command"),
            Step::StartRun(_) => en("run a command"),
            Step::Commit(_) => en("commit"),
            Step::Deliver(bundle) => bundle.title(),
            Step::Sync => en("merge base branch"),
            Step::Push(_) => en("push"),
            Step::Pr(_) => en("new PR"),
            Step::Issue(_) => en("new issue"),
            Step::Change(planned) => planned.change.name(),
        }
    }
}

impl App {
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
        self.reject(proposal);
    }

    pub(super) fn reject(&mut self, proposal: Proposal) {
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

    pub(super) fn carry_out(&mut self, p: Proposal) {
        let title = p.title();
        let quiet = p.about_leader();
        let sends = matches!(p.step, Step::Deliver(_) | Step::Push(_) | Step::Pr(_));
        let w = p.worker.clone();
        let long = sends || matches!(p.step, Step::Sync | Step::Issue(_) | Step::Change(_));
        let (owner, place) = match w.name.as_str() {
            "" => (
                self.store.leader_title(&w.leader),
                Place::Leader(w.leader.clone()),
            ),
            name => (name.into(), Place::Worker(w.session_id.clone())),
        };
        self.awake.tasks += usize::from(long);
        let done = move |app: &mut App, result: Result<String>| {
            app.awake.tasks -= usize::from(long);
            if long {
                let what = if title == "new PR" { "PR" } else { t(title) };
                let (news, bad) = match &result {
                    Ok(_) => (say!("{} done for {}", what, owner), false),
                    Err(_) => (say!("{} failed for {}", what, owner), true),
                };
                app.add_news(news, bad, place);
            }
            if sends {
                app.items_of(&(w.project.clone(), Kind::Prs)).hurry();
            }
            let text = match result {
                Ok(text) => format!("Proposal ({title}) approved. {text}"),
                Err(e) => {
                    app.phone_problem(w.project.clone(), title);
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
            Step::Git(task) => self.create_git(w, task, done),
            Step::Switch => self.switch(w, true, true, done),
            Step::Check(command) => {
                let result = self.store.set_check(&w.project, command);
                done(self, result.map(|()| "The setting is saved.".into()));
            }
            Step::SetRun(run) => {
                let text = format!("Start it with run start {}.", run.name);
                let result = self.store.set_run(&w.project, run);
                done(self, result.map(|()| text));
            }
            Step::RunOff(name) => {
                let result = self.store.remove_run(&w.project, &name);
                done(self, result.map(|()| "It is removed.".into()));
            }
            Step::StartRun(run) => {
                let result = self.start_approved(&w.project, &run, &w.leader);
                done(self, result);
            }
            Step::Continue => self.start_worker(p.worker, p.text, done),
            Step::Sync => self.work(move || delivery::sync(&w), done),
            Step::Push(id) => {
                let job = move || delivery::push(&w, &id).map(|()| "Pushed.".into());
                self.work(job, done);
            }
            Step::Issue(ready) => {
                let (create, folder) = (self.github.source.create, w.project.clone());
                let page = (w.project, Kind::Issues);
                self.work(
                    move || create(&folder, &ready),
                    move |app, result| {
                        app.load(&page);
                        done(app, result);
                    },
                );
            }
            Step::Change(planned) => {
                let (apply, folder) = (self.github.source.apply, w.project.clone());
                let page = (w.project, planned.change.kind);
                self.work(
                    move || apply(&folder, &planned),
                    move |app, result| {
                        app.load(&page);
                        done(app, result);
                    },
                );
            }
            Step::Pr(title) => {
                let body = p.text[title.len()..].trim().to_string();
                self.work(move || delivery::create_pr(&w, &title, &body), done);
            }
        }
    }
}
