//! Proposals to add, change, or remove a command of a project.

use std::path::PathBuf;

use anyhow::{Result, bail};

use super::owner;
use crate::app::App;
use crate::app::inbox::{Proposal, Step};
use crate::language::{say, t};
use crate::run::Run;

impl App {
    pub(super) fn add_run_proposal(
        &mut self,
        leader: &str,
        project: PathBuf,
        step: Step,
        text: String,
    ) -> Result<String> {
        let name = step.run_name().map(String::from);
        let mut waiting = self.inbox.iter().filter(|p| p.worker.project == project);
        if waiting.any(|p| p.step.run_name() == name.as_deref()) {
            bail!("another proposal for this command is still waiting for the user");
        }
        self.add_proposal(Proposal {
            leader: String::new(),
            at: crate::text::now(),
            worker: owner(leader, project),
            step,
            note: String::new(),
            text,
        });
        Ok("The command is waiting for the user's approval.".into())
    }

    pub(super) fn propose_run(
        &mut self,
        leader: &str,
        project: PathBuf,
        mut run: Run,
    ) -> Result<String> {
        let mut only = String::new();
        if let Some(name) = &run.worker {
            let mut all = self.store.workers(leader).into_iter();
            let Some(worker) = all.find(|w| w.name == *name) else {
                bail!("there is no worker {name}");
            };
            only = say!(" It is removed when you delete the worker {}.", name);
            run.worker = Some(worker.session_id);
        }
        let old = self.known(&project, &run.name).ok();
        if old.as_ref() == Some(&run) {
            return Ok("Nothing to change: this command is already approved.".into());
        }
        let when = match run.ask {
            true => t("Every start by a leader needs your approval."),
            false => t("Leaders of this project may then start and stop it without asking again."),
        };
        let kind = match run.service {
            true => t("It keeps running until it is stopped."),
            false => t("It ends by itself."),
        };
        let old = old.map_or(String::new(), |old| {
            say!("It replaces: {}\n\n", old.command)
        });
        let text = say!(
            "Add this command to the project, as \"{}\":\n\n    {}\n\n{}{} {}{}\n\n\
!! It runs outside the sandbox, with all your rights and internet, as in your own terminal.\n\
!! The leader can read everything it prints.",
            run.name,
            run.command,
            old,
            when,
            kind,
            only
        );
        self.add_run_proposal(leader, project, Step::SetRun(run), text)
    }

    pub(super) fn propose_run_off(
        &mut self,
        leader: &str,
        project: PathBuf,
        name: &str,
    ) -> Result<String> {
        let run = self.known(&project, name)?;
        let text = say!(
            "Remove the command \"{}\" from the project:\n\n    {}",
            name,
            run.command
        );
        self.add_run_proposal(leader, project, Step::RunOff(name.into()), text)
    }
}
