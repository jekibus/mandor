//! Removes a command with `[DEL]` in `[DETAILS]`, without the leader.

use std::path::Path;

use anyhow::anyhow;

use crate::app::{App, Popup};
use crate::run::{Run, State};
use crate::view::Buttons;

impl App {
    pub(in crate::app) fn ask_delete_run(&mut self, project: &Path, name: &str) {
        match self.known(project, name) {
            Ok(run) => {
                let asked = Box::new((project.to_path_buf(), run));
                self.popups
                    .push(Popup::DeleteRun(asked, Buttons::default()));
            }
            Err(e) => self.notice(&e),
        }
    }

    /// `run` as the user saw it in the question. It may have changed or started since then.
    pub(in crate::app) fn delete_run(&mut self, project: &Path, run: &Run) {
        let name = &run.name;
        let result = match self.known(project, name) {
            Ok(now) if now != *run => Err(anyhow!("{name} has changed, look at it again")),
            Ok(_) if self.run_state(project, name) == State::Running => {
                Err(anyhow!("{name} is running, stop it first"))
            }
            Ok(_) => self.store.remove_run(project, name),
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            self.notice(&e);
        }
    }

    /// Stop it if it runs.
    pub(in crate::app) fn end_run_named(&mut self, project: &Path, name: &str) {
        let running = self.find_run(project, name).filter(|t| t.session.alive());
        if let Some(id) = running.map(|t| t.id) {
            self.end_run(id, |app, result| {
                if let Err(e) = result {
                    app.notice(&e);
                }
            });
        }
    }
}
