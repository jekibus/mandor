//! Runs the approved commands of a project in their own tabs, for leaders and with the RUN buttons.

mod list;
mod propose;
mod remove;

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use anyhow::{Context, Result, anyhow, bail};

pub(super) use self::list::RunList;
use super::center::{key, parts};
use super::inbox::Step;
use super::jobs::respond;
use super::{App, size_of};
use crate::desk::{Running, TOP, Tab, Term};
use crate::ipc::Reply;
use crate::language::say;
use crate::process::{stop_all, tree};
use crate::remote::{bridge, news};
use crate::run::{Run, State, Wish};
use crate::session::Spec;
use crate::store::Worker;

/// The end of the output that a leader gets.
const LOG: usize = 12_000;
/// Shorter in news, because the leader can ask for the rest.
const NEWS: usize = 3_000;

impl App {
    /// A `run` command from a leader.
    pub(super) fn run_wish(
        &mut self,
        leader: &str,
        project: &str,
        wish: Wish,
        reply: Sender<Reply>,
    ) {
        let project = match self.store.project_path(leader, project) {
            Ok(project) => project,
            Err(e) => return respond(&reply, Err(e)),
        };
        let result = match wish {
            Wish::Set(run) => self.propose_run(leader, project, run),
            Wish::Off(name) => self.propose_run_off(leader, project, &name),
            Wish::List => Ok(self.list_runs(&project)),
            Wish::Log(name) => self.run_log(&project, &name),
            Wish::Start(name) => self.wish_start(leader, project, &name),
            Wish::Restart(name) if self.run_state(&project, &name) != State::Running => {
                self.wish_start(leader, project, &name)
            }
            Wish::Restart(name) => match self.known(&project, &name) {
                Ok(run) if run.ask => Err(anyhow!("stop it first, then start it again")),
                Ok(_) => {
                    let leader = leader.to_string();
                    return self.stop_run(&project.clone(), &name.clone(), move |app, stopped| {
                        let again = |_| app.wish_start(&leader, project, &name);
                        respond(&reply, stopped.and_then(again));
                    });
                }
                Err(e) => Err(e),
            },
            Wish::Stop(name) => {
                return self.stop_run(&project, &name, move |_, stopped| {
                    respond(&reply, stopped.map(|()| "Stopped.".into()));
                });
            }
        };
        respond(&reply, result);
    }

    fn known(&self, project: &Path, name: &str) -> Result<Run> {
        let run = self.store.runs(project).iter().find(|r| r.name == name);
        run.cloned().with_context(|| {
            format!("there is no command {name} in this project, see run list or propose it with run set")
        })
    }

    fn wish_start(&mut self, leader: &str, project: PathBuf, name: &str) -> Result<String> {
        let run = self.known(&project, name)?;
        if self.run_state(&project, name) == State::Running {
            bail!("{name} is already running, read its output with run log");
        }
        if run.ask {
            let text = say!(
                "Run this now in the project folder:\n\n    {}\n\n\
!! It runs outside the sandbox, with all your rights and internet, as in your own terminal.",
                run.command
            );
            return self.add_run_proposal(leader, project, Step::StartRun(run), text);
        }
        self.start_run(&project, &run, leader, true)
    }

    /// `run` as the user saw it in the Inbox. It may have changed since then.
    pub(super) fn start_approved(
        &mut self,
        project: &Path,
        run: &Run,
        leader: &str,
    ) -> Result<String> {
        if self.known(project, &run.name)? != *run {
            bail!("the command has changed since it was proposed");
        }
        self.start_run(project, run, leader, true)
    }

    /// Open it in a tab of this leader, without leaving what the user is looking at. `tell`: the
    /// leader hears when it ends.
    fn start_run(&mut self, project: &Path, run: &Run, leader: &str, tell: bool) -> Result<String> {
        let name = &run.name;
        if self.run_state(project, name) == State::Running {
            bail!("{name} is already running");
        }
        let of = |s: &&crate::session::Session| s.leader.as_deref() == Some(leader);
        let desk_key = self.sessions.iter().find(of).map(key);
        let desk_key = desk_key.context("the leader is not open")?;
        let (area, share) = (self.areas.center, self.center.share);
        let split = self.center.desks.get(&desk_key).is_some_and(|d| d.split);
        let spec = Spec {
            name: name.clone(),
            program: "/bin/sh".into(),
            args: vec!["-c".into(), run.command.clone()],
            env: Vec::new(),
            cwd: project.to_path_buf(),
            // No leader or worker, so their commands do not work here.
            leader: None,
            worker: None,
            tab_of: None,
        };
        let session = (self.spawner)(&spec, size_of(parts(area, split, share)[TOP].body))?;
        let mut term = Term::new(name.clone(), session);
        term.run = Some(Running {
            project: project.to_path_buf(),
            tell: tell.then(|| leader.to_string()),
            stopped: false,
        });
        let old = self.find_run(project, name).map(|t| t.id);
        let mut tab = Some(Tab::Term(Box::new(term)));
        // The tab of the last time is used again, wherever the user moved it.
        for desk in self.center.desks.values_mut() {
            if let Some(place) = old.and_then(|id| desk.term_mut(id)) {
                *place = tab.take().unwrap_or(Tab::Claude);
                break;
            }
        }
        if let Some(tab) = tab {
            let desk = self.center.desks.entry(desk_key).or_default();
            desk.panes[TOP].tabs.push(tab);
        }
        Ok(match run.service {
            true => format!(
                "Started {name}. It may need some seconds: read its output with run log. \
`worker wait` tells you if it ends."
            ),
            false => format!("Started {name}. `worker wait` tells you the result."),
        })
    }

    fn find_run(&self, project: &Path, name: &str) -> Option<&Term> {
        let mut all = self.center.desks.values().flat_map(|d| d.terms());
        all.find(|t| t.name == name && t.run.as_ref().is_some_and(|r| r.project == project))
    }

    pub(super) fn run_state(&self, project: &Path, name: &str) -> State {
        self.find_run(project, name).map_or(State::Off, Term::state)
    }

    fn list_runs(&self, project: &Path) -> String {
        let runs = self.store.runs(project);
        let shared = shared(&news::sites());
        if runs.is_empty() {
            return format!("No commands yet. Propose one with run set.{shared}");
        }
        let line = |r: &Run| {
            let state = self.run_state(project, &r.name).text();
            let kind = if r.service { "service" } else { "task" };
            let ask = if r.ask {
                ", every start is approved"
            } else {
                ""
            };
            let id = r.worker.as_deref();
            let worker = id.and_then(|id| self.store.worker_by_id(id));
            let worker = worker.map_or(String::new(), |w| format!(", for worker {}", w.name));
            format!("{} [{state}] {kind}{ask}{worker}: {}", r.name, r.command)
        };
        runs.iter().map(line).collect::<Vec<_>>().join("\n") + &shared
    }

    fn run_log(&self, project: &Path, name: &str) -> Result<String> {
        self.known(project, name)?;
        let Some(term) = self.find_run(project, name) else {
            return Ok(format!("{name} is not running, and has no output."));
        };
        let text = term.session.screen().tail(LOG);
        Ok(format!("[{}]\n{text}", term.state().text()))
    }

    /// Stop it with everything it started. Its tab stays, so that the output can still be read.
    fn stop_run(
        &mut self,
        project: &Path,
        name: &str,
        then: impl FnOnce(&mut App, Result<()>) + Send + 'static,
    ) {
        let id = self.find_run(project, name).filter(|t| t.session.alive());
        let Some(id) = id.map(|t| t.id) else {
            return then(self, Err(anyhow!("{name} is not running")));
        };
        self.end_run(id, then);
    }

    pub(super) fn end_run(
        &mut self,
        id: u64,
        then: impl FnOnce(&mut App, Result<()>) + Send + 'static,
    ) {
        let mut desks = self.center.desks.values_mut();
        let Some(Tab::Term(term)) = desks.find_map(|d| d.term_mut(id)) else {
            return;
        };
        if let Some(run) = &mut term.run {
            (run.stopped, run.tell) = (true, None);
        }
        let name = term.name.clone();
        // Looked up while it still runs, because its programs lose their parent after that.
        let all = term.session.pid.map(tree).unwrap_or_default();
        self.work(
            move || stop_all(&all),
            move |app, left| {
                let result = match left {
                    0 => Ok(()),
                    n => Err(anyhow!("{n} programs of {name} cannot be stopped")),
                };
                then(app, result);
            },
        );
    }

    /// Commands that still run in the tabs of this session.
    pub(super) fn runs_of(&self, key: &str) -> Vec<(u64, String)> {
        let terms = self.center.desks.get(key).into_iter();
        let terms = terms.flat_map(|desk| desk.terms());
        let runs = terms.filter(|t| t.run.is_some() && t.session.alive());
        runs.map(|t| (t.id, t.name.clone())).collect()
    }

    pub(super) fn stop_runs_of(&mut self, key: &str) {
        for (id, _) in self.runs_of(key) {
            self.end_run(id, |app, result| {
                if let Err(e) = result {
                    app.notice(&e);
                }
            });
        }
    }

    /// Tell leaders about commands that ended by themselves.
    pub(super) fn finish_runs(&mut self) {
        let mut news = Vec::new();
        for desk in self.center.desks.values_mut() {
            for term in desk.terms_mut() {
                let State::Ended(_) = term.state() else {
                    continue;
                };
                // The last output may arrive just after the end.
                if !term.session.quiet() {
                    continue;
                }
                let state = term.state().text();
                let Some(run) = &mut term.run else { continue };
                if let Some(leader) = run.tell.take() {
                    let text = term.session.screen().tail(NEWS);
                    let text = format!("Command {} {state}. Last output:\n{text}", term.name);
                    news.push((owner(&leader, run.project.clone()), text));
                }
            }
        }
        for (owner, text) in news {
            self.tell(&owner, text);
        }
    }

    /// The button behind a command in `[DETAILS]`.
    pub(super) fn toggle_run(&mut self, project: &Path, name: &str) {
        let leader = self
            .sessions
            .get(self.active)
            .and_then(|s| s.leader.clone());
        let Some(leader) = leader else { return };
        if self.run_state(project, name) == State::Running {
            return self.stop_run(project, name, |app, result| {
                if let Err(e) = result {
                    app.notice(&e);
                }
            });
        }
        let run = self.known(project, name);
        // The click is the approval, also for a command that asks every time.
        let started = run.and_then(|run| self.start_run(project, &run, &leader, false));
        if let Err(e) = started {
            self.notice(&e);
        }
    }

    /// Show its tab, if it has one.
    pub(super) fn show_run(&mut self, project: &Path, name: &str) {
        let Some(id) = self.find_run(project, name).map(|t| t.id) else {
            return;
        };
        let mut desks = self.center.desks.iter_mut();
        let found = desks.find_map(|(key, desk)| desk.show_term(id).then(|| key.clone()));
        // Another leader of this project may have started it.
        let session = self.sessions.iter().position(|s| Some(key(s)) == found);
        if let Some(i) = session.filter(|i| *i != self.active) {
            self.active = i;
        }
    }
}

/// How commands reach the sites that another computer shares, for example those behind its VPN.
fn shared(sites: &[String]) -> String {
    if sites.is_empty() {
        return String::new();
    }
    let line = |s: &String| format!("\n{s}: use 127.0.0.1:{} in run commands", bridge::port(s));
    let lines: String = sites.iter().map(line).collect();
    format!("\n\nServers shared by the computer of the user, while it is connected:{lines}")
}

/// Does not belong to any worker.
fn owner(leader: &str, project: PathBuf) -> Worker {
    Worker {
        leader: leader.into(),
        project,
        ..Worker::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_address_of_shared_servers() {
        assert_eq!(shared(&[]), "");
        let text = shared(&["10.0.0.1:8000".into()]);
        let address = format!("127.0.0.1:{}", bridge::port("10.0.0.1:8000"));
        assert!(text.contains("10.0.0.1:8000") && text.contains(&address));
    }
}
