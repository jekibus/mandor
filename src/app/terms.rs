//! Plain terminal tabs, running in the session's folder with the user's full rights.

use anyhow::Result;

use super::center::parts;
use super::{App, Popup, size_of};
use crate::desk::{BOTTOM, Desk, Tab, Term};
use crate::language::say;
use crate::session::Spec;
use crate::view::Buttons;

fn shell() -> String {
    std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into())
}

fn alive(desk: &Desk) -> usize {
    desk.terms().filter(|t| t.session.alive()).count()
}

impl App {
    /// A session with only a shell, which needs no account or project.
    pub(super) fn open_shell(&mut self) -> Result<()> {
        let names = (1..).map(|n| match n {
            1 => "terminal".to_string(),
            n => say!("terminal {}", n),
        });
        let mut free = names.filter(|name| self.sessions.iter().all(|s| s.name != *name));
        self.open(&Spec {
            name: free.next().unwrap_or_default(),
            program: shell(),
            args: vec!["-l".into()],
            env: Vec::new(),
            cwd: self.store.home().to_path_buf(),
            leader: None,
            worker: None,
            tab_of: None,
        })
    }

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
            program: shell(),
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
            Some(Tab::Term(term))
                if term.session.running() || (term.run.is_some() && term.session.alive()) =>
            {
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
        let running = self
            .center
            .desks
            .values()
            .flat_map(|d| d.terms())
            .any(|t| t.id == id && t.run.is_some() && t.session.alive());
        if running {
            // Also what it started, such as the programs of a dev server.
            self.end_run(id, |app, result| {
                if let Err(e) = result {
                    app.notice(&e);
                }
            });
        }
        for desk in self.center.desks.values_mut() {
            desk.close_terms(|t| t.id == id);
        }
    }

    /// Without the commands of a leader, which stop with it.
    pub(super) fn terminals_of(&self, key: &str) -> usize {
        let all = self.center.desks.get(key).map_or(0, alive);
        all.saturating_sub(self.runs_of(key).len())
    }

    pub(super) fn count_terminals(&self) -> usize {
        let desks = self.center.desks.values();
        desks.map(alive).sum()
    }
}
