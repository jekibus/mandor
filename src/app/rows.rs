//! The rows of the left column: sessions, and workers that stopped together with Mandor.

use super::App;
use crate::columns::{Branch, Row, Status, Target};
use crate::store::Worker;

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

    /// Without the ones the user closed. Those are only in the worker list.
    fn stopped(&self, leader: &str) -> impl Iterator<Item = &Worker> {
        let all = self.store.all_workers().iter();
        all.filter(move |w| w.leader == leader && !w.closed && self.session_of(w).is_none())
    }

    fn stopped_rows(&self, leader: Option<&str>) -> Vec<Row> {
        let all = leader.into_iter().flat_map(|name| self.stopped(name));
        let row = |w: &Worker| Row {
            target: Target::Stopped(w.session_id.clone()),
            name: format!("{} {}", w.name, w.account),
            status: Status::stopped(),
            active: false,
            branch: Branch {
                child: true,
                more: false,
            },
        };
        all.map(row).collect()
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

    pub(super) fn mark_closed(&mut self, id: &str, closed: bool) {
        if let Err(e) = self.store.set_closed(id, closed) {
            self.notice(&e);
        }
    }
}
