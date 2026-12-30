//! Plain terminal tabs, running in the session's folder with the user's full rights.

use super::center::parts;
use super::{App, Popup, size_of};
use crate::desk::{BOTTOM, Tab, Term};
use crate::session::Spec;
use crate::view::Buttons;

impl App {
    /// Open in this row. Until the view is split, always below Claude.
    pub(super) fn open_terminal(&mut self, pane: usize) {
        let place = self.place().map(|p| p.dir);
        let Some(s) = self.sessions.get(self.active) else {
            return;
        };
        let tab_of = s.worker.clone();
        let cwd = place.unwrap_or_else(|| s.cwd.clone());
        let (area, share) = (self.areas.center, self.center.share);
        let Some(desk) = self.desk() else {
            return;
        };
        let (name, pane) = (desk.term_name(), if desk.split { pane } else { BOTTOM });
        // No leader or worker, so their commands do not work here.
        let spec = Spec {
            name: name.clone(),
            program: std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into()),
            args: vec!["-l".into()],
            env: Vec::new(),
            cwd,
            leader: None,
            worker: None,
            tab_of,
        };
        let size = size_of(parts(area, true, share)[pane].body);
        match (self.spawner)(&spec, size) {
            Ok(session) => {
                if let Some(desk) = self.desk() {
                    let term = Term::new(name, session);
                    desk.add_to(pane, Tab::Term(Box::new(term)));
                    desk.focus = pane;
                }
            }
            Err(e) => self.notice(&e),
        }
    }

    /// Close a tab. A terminal that is still running something is confirmed first.
    pub(super) fn close_tab(&mut self, pane: usize, i: usize) {
        let Some(desk) = self.desk() else {
            return;
        };
        match desk.panes[pane].tabs.get(i) {
            Some(Tab::Term(term)) if term.session.running() => {
                let asked = Popup::CloseTerm(term.id, Buttons::default());
                self.popups.push(asked);
            }
            Some(Tab::File(file)) if file.viewer.doc.dirty() => {
                let key = file.key;
                self.ask_close(key);
            }
            _ => desk.close(pane, i),
        }
    }

    pub(super) fn close_terminal(&mut self, id: u64) {
        for desk in self.center.desks.values_mut() {
            desk.close_terms(|t| t.id == id);
        }
    }

    pub(super) fn terminals_of(&self, key: &str) -> usize {
        self.center.desks.get(key).map_or(0, |d| d.terms().count())
    }

    pub(super) fn count_terminals(&self) -> usize {
        let desks = self.center.desks.values();
        desks.map(|d| d.terms().count()).sum()
    }
}
