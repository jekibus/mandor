//! The project check that runs before a commit enters the Inbox.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use anyhow::{Result, bail};

use super::App;
use super::inbox::{Proposal, Step};
use super::jobs::respond;
use crate::check::{self, Check, Outcome};
use crate::delivery;
use crate::ipc::Reply;
use crate::language::{say, t};
use crate::process::{MARKER, Tracker};
use crate::session::lock;
use crate::store::Worker;

/// A running check, and the commits waiting for its result.
struct Running {
    /// Worker ID.
    id: String,
    /// Folder content when the check started.
    folder: String,
    proposals: Vec<Proposal>,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
pub struct Checks {
    running: Vec<Running>,
    /// The last passing check of each worker: folder content, command, and duration.
    /// Several commits from the same folder only need one check.
    passed: HashMap<String, (String, String, u64)>,
    /// So that checks stop too when Mandor closes.
    pub tracker: Option<Arc<Mutex<Tracker>>>,
}

impl Checks {
    pub fn proposals(&self) -> impl Iterator<Item = &Proposal> {
        self.running.iter().flat_map(|r| &r.proposals)
    }

    pub fn active(&self, id: &str) -> bool {
        self.running.iter().any(|r| r.id == id)
    }

    fn start(&self, w: &Worker, command: &str, hidden: &[PathBuf]) -> Result<Check> {
        let Some(tracker) = &self.tracker else {
            return Check::start(&w.worktree, command, hidden, None);
        };
        // Locked while starting, so that it cannot slip through when Mandor closes.
        let mut tracker = lock(tracker);
        let marker = tracker.marker().to_string();
        let check = Check::start(&w.worktree, command, hidden, Some((MARKER, &marker)))?;
        tracker.add_root(check.pid(), "");
        Ok(check)
    }
}

fn passed(command: &str, seconds: u64, whole: bool) -> String {
    let mut text = say!("Check    {} · passed · {}s", command, seconds);
    if !whole {
        text += t("\n!! The check ran on the whole folder. The proposal holds only part of it.");
    }
    text
}

impl App {
    pub(super) fn cancel_check(&mut self, id: &str) {
        for r in self.checks.running.extract_if(.., |r| r.id == id) {
            r.cancel.store(true, Ordering::Release);
        }
        self.mark_checking(id);
    }

    fn mark_checking(&mut self, id: &str) {
        let active = self.checks.active(id);
        let mut sessions = self.sessions.iter_mut();
        if let Some(s) = sessions.find(|s| s.worker.as_deref() == Some(id)) {
            s.checking = active;
        }
    }

    /// A commit with locked content: check it first, or send it straight to the Inbox.
    pub(super) fn check_commit(&mut self, mut p: Proposal, skip: bool) -> Result<String> {
        let waiting = format!(
            "Proposal ({}) is waiting for the user's approval.",
            p.title()
        );
        let Some(commit) = p.commit() else {
            bail!("this is not a commit");
        };
        let (folder, whole) = (commit.folder.clone(), commit.whole());
        let id = p.worker.session_id.clone();
        if let Some(r) = self.checks.running.iter_mut().find(|r| r.id == id) {
            if skip || r.folder != folder {
                bail!("a check is still running for this worker, wait for its result first");
            }
            r.proposals.push(p);
            return Ok("This commit waits for the check that is already running.".into());
        }
        let Some(command) = self.store.check(&p.worker.project).cloned() else {
            p.note = t("!! No check is set for this project.").into();
            self.add_proposal(p);
            return Ok(format!(
                "{waiting} No check is set for this project. If its rules name one, such as lint \
and tests, propose it once with the same mandor program: check set --project <folder> --command \
<command>. Mandor then runs it before every commit. See mandor --help."
            ));
        };
        if skip {
            p.note = say!("!! The leader skipped the check ({}).", command);
            self.add_proposal(p);
            return Ok(waiting);
        }
        if let Some((old, by, seconds)) = self.checks.passed.get(&id)
            && (old, by) == (&folder, &command)
        {
            p.note = passed(&command, *seconds, whole);
            self.add_proposal(p);
            return Ok(waiting);
        }
        let check = self
            .checks
            .start(&p.worker, &command, &self.store.secrets())?;
        let cancel = Arc::new(AtomicBool::new(false));
        let (stop, worker) = (cancel.clone(), p.worker.clone());
        let text = format!(
            "Mandor is running `{command}` in the worker's folder. The proposal goes to the Inbox \
only if it passes. `worker wait` tells you the result."
        );
        self.checks.running.push(Running {
            id: id.clone(),
            folder,
            proposals: vec![p],
            cancel,
        });
        self.mark_checking(&id);
        let job = move || {
            let outcome = check.finish(&stop);
            (outcome, delivery::folder(&worker.worktree).ok(), stop)
        };
        self.work(job, move |app, (outcome, now, stop)| {
            // Cancelled ones have already been removed from the list.
            let mut all = app.checks.running.iter();
            if let Some(i) = all.position(|r| Arc::ptr_eq(&r.cancel, &stop)) {
                let running = app.checks.running.remove(i);
                app.mark_checking(&id);
                app.checked(running, &command, outcome, now);
            }
        });
        Ok(text)
    }

    fn checked(&mut self, r: Running, command: &str, outcome: Outcome, now: Option<String>) {
        let Some(worker) = r.proposals.first().map(|p| p.worker.clone()) else {
            return;
        };
        let title = r.proposals[0].title();
        let seconds = outcome.seconds;
        if let Some(why) = outcome.failure {
            let text = format!(
                "The check `{command}` failed ({why}, {seconds}s), so nothing was proposed ({title}). \
Ask the worker to fix it, then propose it again. Last output:\n{}",
                outcome.tail
            );
            return self.tell(&worker, text);
        }
        let changed = now.as_ref() != Some(&r.folder);
        for mut p in r.proposals {
            let whole = p.commit().is_some_and(|c| c.whole());
            p.note = passed(command, seconds, whole);
            if changed {
                p.note += t("\n!! Files changed while the check was running.");
            }
            self.add_proposal(p);
        }
        if !changed {
            let result = (r.folder, command.to_string(), seconds);
            self.checks.passed.insert(r.id, result);
        }
        let text = format!(
            "The check `{command}` passed ({seconds}s). The proposal ({title}) is waiting for the \
user's approval in the Inbox."
        );
        self.tell(&worker, text);
    }

    /// The leader proposes a check command for a project. `None` turns it off.
    pub(super) fn propose_check(
        &mut self,
        leader: &str,
        project: &str,
        command: Option<String>,
        reply: Sender<Reply>,
    ) {
        let result = self.add_check_proposal(leader, project, command);
        respond(&reply, result);
    }

    fn add_check_proposal(
        &mut self,
        leader: &str,
        project: &str,
        command: Option<String>,
    ) -> Result<String> {
        let project = self.store.project_path(leader, project)?;
        let command = command.map(|c| check::validate(&c)).transpose()?;
        let old = self.store.check(&project);
        if old == command.as_ref() {
            return Ok("Nothing to change: that is already the current setting.".into());
        }
        let mut waiting = self.inbox.iter();
        if waiting.any(|p| matches!(p.step, Step::Check(_)) && p.worker.project == project) {
            bail!("another check proposal for this project is still waiting for the user");
        }
        let old = old.map_or(t("none").into(), |c| say!("`{}`", c));
        let text = match &command {
            Some(command) => say!(
                "Run this before every commit in this project:\n\n    {}\n\n\
A commit goes to the Inbox only if it passes. It runs in the worker's folder, can only write \
there, and has no internet.\n\nCurrent check: {}",
                command,
                old
            ),
            None => say!(
                "!! Stop checking commits in this project.\n\nCurrent check: {}",
                old
            ),
        };
        self.add_proposal(Proposal {
            leader: String::new(),
            at: crate::text::now(),
            // Does not belong to any worker.
            worker: Worker {
                leader: leader.into(),
                project,
                ..Worker::default()
            },
            step: Step::Check(command),
            note: String::new(),
            text,
        });
        Ok("The check is waiting for the user's approval.".into())
    }
}
