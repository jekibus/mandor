//! Account limits on screen, and the account choice for new workers.

use anyhow::{Context, Result};

use super::inbox::Step;
use super::{App, Popup};
use crate::language::{say, t};
use crate::limits;

/// Accounts shown in the Inbox for a new worker.
#[derive(Default)]
pub struct Accounts {
    pub choices: Vec<limits::Choice>,
    pub warning: Option<String>,
}

impl App {
    /// News from a session's statusline.
    pub(super) fn record_limits(&mut self, leader: &str, id: &str, data: &str) -> Result<()> {
        let (account, session) = match id {
            "" => (self.store.leader_account(leader), leader),
            id => (self.store.worker_by_id(id).map(|w| w.account.clone()), id),
        };
        let account = account.context("unknown session")?;
        self.limits.record(&account, session, data)
    }

    pub(super) fn open_limits(&mut self) {
        if !matches!(self.popups.last(), Some(Popup::Limits(_))) {
            self.popups.push(Popup::Limits(limits::Hits::default()));
        }
    }

    pub(super) fn next_language(&mut self) {
        let next = self.store.language().next();
        if let Err(e) = self.store.set_language(next) {
            self.notice(&e);
        }
    }

    /// Names of open sessions and their estimated cost.
    pub(super) fn costs(&self) -> Vec<limits::Open> {
        let row = |(i, s): (usize, &crate::session::Session)| {
            let key = s.worker.as_ref().or(s.leader.as_ref())?;
            let cost = self.limits.costs.get(key).copied();
            Some((i, s.name.clone(), cost))
        };
        self.sessions.iter().enumerate().filter_map(row).collect()
    }

    /// Accounts checked for the project of the top proposal. Mandor never changes
    /// them by itself, because not every account has that project.
    pub(super) fn accounts(&self) -> Accounts {
        let Some(p) = self.inbox.first() else {
            return Accounts::default();
        };
        let w = &p.worker;
        if matches!(p.step, Step::Switch) {
            let missing = self.missing_project(&w.leader, &w.account);
            let missing = missing.filter(|_| p.about_leader());
            let missing =
                missing.map(|p| say!("!! {} is not checked for project {}.", w.account, p));
            return Accounts {
                choices: self.limits.choices(&self.other_accounts(w)),
                warning: missing.or(self.limits.warning(&w.account)),
            };
        }
        if !p.starts_worker() {
            return Accounts::default();
        }
        let choices = self.store.worker_accounts(&w.leader, &w.project);
        let warning = self.limits.warning(&w.account).map(|text| {
            let hint = match choices.len() {
                0 | 1 => t("No other account is checked for this project."),
                _ => t("Pick another one, or approve to keep it."),
            };
            format!("{text} {hint}")
        });
        Accounts {
            choices: self.limits.choices(&choices),
            warning,
        }
    }

    /// The user changes the account of the top worker proposal.
    pub(super) fn pick_account(&mut self, name: String) {
        let allowed = self.accounts().choices;
        if let Some(p) = self.inbox.first_mut()
            && allowed.iter().any(|(a, _)| *a == name)
        {
            p.worker.account = name;
        }
    }
}
