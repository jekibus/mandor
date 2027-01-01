//! The rows of the left column: sessions, and workers that are stopped but not deleted.

use super::App;
use crate::columns::{Branch, Row, Status, Target};
use crate::language::say;
use crate::store::Worker;

/// The most stopped workers shown below one leader. The rest is behind `[MORE]`.
const STOPPED: usize = 3;
/// On a short screen, where they would push away the Inbox.
const SHORT: u16 = 30;

impl App {
    /// Workers stand below their leader, first the open ones.
    pub(super) fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut top: Option<&str> = None;
        for (i, s) in self.sessions.iter().enumerate() {
            let child = s.leader.is_none() && top.is_some() && self.leader_of(s) == top;
            if !child {
                rows.extend(self.stopped_rows(top));
                top = s.leader.as_deref();
            }
            rows.push(Row {
                target: Target::Session(i),
                name: s.name.clone(),
                status: Status::of(s),
                active: i == self.active,
                branch: Branch { child, more: false },
            });
        }
        rows.extend(self.stopped_rows(top));
        for i in 1..rows.len() {
            rows[i - 1].branch.more = rows[i].branch.child;
        }
        rows
    }

    /// Newest first.
    fn stopped(&self, leader: &str) -> impl Iterator<Item = &Worker> {
        let all = self.store.all_workers().iter().rev();
        let busy = |w: &Worker| self.workers.busy.contains(&w.session_id);
        all.filter(move |w| w.leader == leader && !busy(w) && self.session_of(w).is_none())
    }

    fn stopped_rows(&self, leader: Option<&str>) -> Vec<Row> {
        let all: Vec<_> = leader
            .into_iter()
            .flat_map(|name| self.stopped(name))
            .collect();
        let most = match self.areas.center.height < SHORT {
            true => 1,
            false => STOPPED,
        };
        let row = |target, name| Row {
            target,
            name,
            status: Status::stopped(),
            active: false,
            branch: Branch {
                child: true,
                more: false,
            },
        };
        let one = |w: &&Worker| {
            let target = Target::Stopped(w.session_id.clone());
            row(target, format!("{} {}", w.name, w.account))
        };
        let mut rows: Vec<_> = all.iter().take(most).map(one).collect();
        if all.len() > most {
            rows.push(row(Target::More, say!("+{} more", all.len() - most)));
        }
        rows
    }

    /// Only called when the user clicks it.
    pub(super) fn open_stopped(&mut self, id: &str) {
        let Some(worker) = self.store.worker_by_id(id).cloned() else {
            return;
        };
        match self.open_worker(&worker) {
            Ok(()) => self.active = self.session_of(&worker).unwrap_or(self.active),
            Err(e) => self.notice(&e),
        }
    }
}
