//! Moves a leader or worker to another account. Always approved by the user: in the Inbox when its
//! limit is reached, or in the popup of `[ACCOUNT]`.

use std::time::Duration;

use anyhow::{Context, Result, bail};

use super::App;
use super::inbox::{Proposal, Step};
use crate::claude;
use crate::language::{say, t};
use crate::limits::FULL;
use crate::store::Worker;

const CONTINUE: &str = "You were moved to another account and stopped for that. Continue where \
you left off. Background commands were stopped, so start the ones you still need again.";

impl App {
    /// Other accounts to choose from. For a worker, only those checked for its project.
    pub(super) fn other_accounts(&self, w: &Worker) -> Vec<String> {
        let (mut all, now) = match w.name.as_str() {
            "" => (
                self.limits.names.clone(),
                self.store.leader_account(&w.leader),
            ),
            _ => (
                self.store.worker_accounts(&w.leader, &w.project),
                self.account_now(w),
            ),
        };
        all.retain(|a| Some(a) != now.as_ref());
        all
    }

    fn account_now(&self, w: &Worker) -> Option<String> {
        let found = self.store.worker_by_id(&w.session_id);
        found.map(|w| w.account.clone())
    }

    /// The leader's projects that do not have this account checked.
    pub(super) fn missing_project(&self, leader: &str, account: &str) -> Option<String> {
        let mut all = self.store.projects(leader).into_iter();
        let has = |p: &std::path::PathBuf| {
            let accounts = self.store.worker_accounts(leader, p);
            accounts.iter().any(|a| a == account)
        };
        let project = all.find(|p| !has(p))?;
        Some(project.file_name()?.to_string_lossy().into())
    }

    /// Claude stopped halfway. Offer another account if the limit caused it.
    pub(super) fn failed(&mut self, w: Worker, account: &str, error: &str) -> bool {
        // A short server throttle is also reported as `rate_limit`.
        let used = self.limits.used(account);
        if !error.starts_with("rate_limit") || used.is_some_and(|used| used < FULL) {
            return false;
        }
        self.propose_switch(w, account).is_ok()
    }

    fn propose_switch(&mut self, mut w: Worker, old: &str) -> Result<()> {
        let mut waiting = self.inbox.iter();
        let same = |p: &Proposal| {
            matches!(p.step, Step::Switch)
                && (&p.worker.leader, &p.worker.session_id) == (&w.leader, &w.session_id)
        };
        if waiting.any(same) {
            bail!("this session already has a switch waiting in the Inbox");
        }
        let others = self.other_accounts(&w);
        // The one with the most room comes first, but the user decides.
        let leader = w.name.is_empty();
        let rank = |a: &&String| {
            let missing = leader && self.missing_project(&w.leader, a).is_some();
            (missing, self.limits.used(a).unwrap_or(0))
        };
        let Some(new) = others.iter().min_by_key(rank).cloned() else {
            bail!("no other account is checked for this project");
        };
        w.account = new;
        let who = match leader {
            true => say!("Leader {}", self.store.leader_title(&w.leader)),
            false => say!("Worker {}", w.name),
        };
        let mut text = say!(
            "!! {} stopped because account {} reached its limit.\n\n",
            who,
            old
        );
        text += t("If you approve:\n\
- The session stops and opens again on the account chosen above.\n\
- Its whole conversation is sent through that account from then on.\n\
- Claude asks you to confirm on its screen: \"Copy to ... and continue\", then \"Continue\". \
Its first choice is Exit, so do not just press Enter. It may ask to trust the folder first.\n\
- Mandor then asks it to continue where it left off.\n");
        if leader {
            text += &say!(
                "- It can still read the project memory of {}, but not change it.\n\
- New memories are saved on the new account.\n",
                old
            );
        }
        text += &say!("\nThe old conversation stays on {}.", old);
        self.add_proposal(Proposal {
            leader: String::new(),
            at: crate::text::now(),
            worker: w,
            step: Step::Switch,
            note: String::new(),
            text,
        });
        Ok(())
    }

    /// After approval. If it fails, the session is reopened on the old account. `open`: open it
    /// again. `halfway`: then ask it to go on.
    pub(super) fn switch(
        &mut self,
        w: Worker,
        open: bool,
        halfway: bool,
        done: impl FnOnce(&mut App, Result<String>) + Send + 'static,
    ) {
        let leader = w.name.is_empty();
        let found = match leader {
            true => self.store.leader_account(&w.leader),
            false => self.account_now(&w),
        };
        let cwd = match leader {
            true => self.store.leader_dir(&w.leader),
            false => w.worktree.clone(),
        };
        let Some(old) = found.filter(|_| self.other_accounts(&w).contains(&w.account)) else {
            return done(self, Err(anyhow::anyhow!("this account cannot be used")));
        };
        let session = match leader {
            true => {
                let mut all = self.sessions.iter();
                all.position(|s| s.leader.as_ref() == Some(&w.leader))
            }
            false => self.session_of(&w),
        };
        let shown = session == Some(self.active);
        let alive = session.is_some_and(|i| self.sessions[i].alive());
        if let Some(i) = session {
            self.sessions[i].stop();
            self.sessions.remove(i);
            // Not to be opened by hand until it is on the other account.
            self.workers.busy.insert(w.session_id.clone());
            if self.active > i {
                self.active -= 1;
            }
            self.active = self.active.min(self.sessions.len().saturating_sub(1));
        }
        let (home, new) = (self.store.home().to_path_buf(), w.account.clone());
        let job = move || {
            if alive {
                // Give Claude time to write the end of its conversation.
                std::thread::sleep(Duration::from_secs(1));
            }
            claude::copy_conversation(&home, &old, &new, &cwd)
        };
        self.work(job, move |app, copied| {
            let copied = copied.and_then(|()| app.store.set_account(&w));
            app.workers.busy.remove(&w.session_id);
            let opened = match open {
                true => app.reopen_switched(&w, shown),
                false => Ok(()),
            };
            let result = copied.and(opened);
            if open
                && result.is_ok()
                && let Some(s) = app.sessions.last_mut()
            {
                s.expect_question();
                if halfway {
                    s.queue(CONTINUE);
                }
            }
            app.show_home();
            done(
                app,
                result.map(|()| format!("It now uses account {}.", w.account)),
            );
        });
    }

    fn reopen_switched(&mut self, w: &Worker, shown: bool) -> Result<()> {
        if w.name.is_empty() {
            let spec = self.store.resume_leader(&w.leader)?;
            self.open_behind(&spec)?;
        } else {
            let id = &w.session_id;
            let worker = self.store.worker_by_id(id).cloned();
            self.open_worker(&worker.context("the worker does not exist")?)?;
        }
        if shown {
            self.active = self.sessions.len() - 1;
        }
        Ok(())
    }
}

/// A leader in the Inbox: a proposal without a worker name.
pub fn leader_as_worker(leader: &str) -> Worker {
    Worker {
        leader: leader.into(),
        ..Worker::default()
    }
}
