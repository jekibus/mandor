//! `[ACCOUNT]`: the user moves the open session to another account. The popup is the approval, so
//! this does not go through the Inbox.

use std::collections::VecDeque;

use anyhow::anyhow;

use super::inbox::Step;
use super::switch::leader_as_worker;
use super::{App, Popup};
use crate::account::{Account, AccountPopup, Answer, Item};
use crate::columns::Status;
use crate::session::Input;
use crate::store::Worker;

impl App {
    pub(super) fn ask_account(&mut self, session: usize) {
        let Some(s) = self.sessions.get(session) else {
            return;
        };
        let worker = s.worker.as_ref().and_then(|id| self.store.worker_by_id(id));
        let items: Vec<Item> = match (worker, &s.leader) {
            (Some(w), _) => vec![self.account_item(w.clone())],
            (None, Some(leader)) => {
                let workers = self.store.workers(leader);
                let all = [leader_as_worker(leader)].into_iter().chain(workers);
                all.map(|w| self.account_item(w)).collect()
            }
            (None, None) => return,
        };
        let main = &items[0];
        let accounts = self.limits.names.iter().map(|name| {
            let missing = match main.worker.name.as_str() {
                "" => self.missing_project(&main.worker.leader, name),
                _ => None,
            };
            let missing = missing.map(|p| format!("!! {name} is not checked for project {p}."));
            Account {
                name: name.clone(),
                usage: self.limits.get(name),
                warnings: missing
                    .into_iter()
                    .chain(self.limits.warning(name))
                    .collect(),
            }
        });
        let accounts: Vec<_> = accounts.collect();
        // The one with the most room is picked first, but the user decides.
        let others = accounts.iter().enumerate();
        let others = others.filter(|(_, a)| a.name != main.now && main.allowed.contains(&a.name));
        let best = others.min_by_key(|(_, a)| {
            let missing = self.missing_project(&main.worker.leader, &a.name);
            let missing = main.worker.name.is_empty() && missing.is_some();
            (missing, self.limits.used(&a.name).unwrap_or(0))
        });
        let now = || accounts.iter().position(|a| a.name == main.now);
        let picked = best.map(|(i, _)| i).or_else(now).unwrap_or(0);
        let popup = AccountPopup::new(items, accounts, picked);
        self.popups.push(Popup::Account(Box::new(popup)));
    }

    fn account_item(&self, w: Worker) -> Item {
        let leader = w.name.is_empty();
        let session = self.sessions.iter().find(|s| match leader {
            true => s.leader.as_ref() == Some(&w.leader),
            false => s.worker.as_ref() == Some(&w.session_id),
        });
        let session = session.filter(|s| s.alive());
        let allowed = match leader {
            true => self.limits.names.clone(),
            false => self.store.worker_accounts(&w.leader, &w.project),
        };
        let now = match leader {
            true => self.store.leader_account(&w.leader).unwrap_or_default(),
            false => w.account.clone(),
        };
        Item {
            name: match leader {
                true => self.store.leader_title(&w.leader),
                false => w.name.clone(),
            },
            status: session.map_or(Status::stopped(), Status::of).text(20),
            now,
            allowed,
            open: session.is_some(),
            // Without news the title of Claude still says whether it works.
            halfway: session.is_some_and(|s| s.attention || s.working() == Some(true)),
            draft: session.is_some_and(|s| s.screen().input() == Input::Draft),
            worker: w,
        }
    }

    pub(super) fn account_answered(&mut self, answer: Answer) {
        let Some(Popup::Account(popup)) = self.popups.last() else {
            return;
        };
        match answer {
            Answer::Stay => {}
            Answer::Close => self.close_popup(),
            Answer::Move => {
                let moves = popup.moves();
                if !moves.is_empty() {
                    self.popups.clear();
                    self.move_next(moves.into());
                }
            }
        }
    }

    /// One after another, the leader first.
    fn move_next(&mut self, mut left: VecDeque<Worker>) {
        let Some(w) = left.pop_front() else {
            return;
        };
        // Looked up again, because it may have changed while the popup was open.
        let item = self.account_item(w.clone());
        // An offer to switch because of the limit is settled by this.
        self.inbox.retain(|p| {
            let same = (&p.worker.leader, &p.worker.session_id) == (&w.leader, &w.session_id);
            !(same && matches!(p.step, Step::Switch))
        });
        self.switch(w, item.open, item.halfway, move |app, result| {
            if let Err(e) = result {
                app.notice(&anyhow!("{}: {e:#}", item.name));
            }
            app.move_next(left);
        });
    }
}
