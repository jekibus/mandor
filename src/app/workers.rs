//! Commands from the leader and news from workers.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Sender;

use anyhow::{Context, Result, bail};

use super::App;
use super::jobs::respond;
use crate::command::{self, Command};
use crate::ipc::{Reply, Request};
use crate::language::say;
use crate::notify::{Kind, Place};
use crate::store::Worker;

#[derive(Default)]
pub struct Workers {
    /// Status and last answer of each worker, looked up by its ID.
    reports: HashMap<String, (String, String)>,
    /// News the leader has not picked up yet.
    news: HashMap<String, Vec<String>>,
    /// Leaders that are waiting for news.
    waiting: HashMap<String, Sender<Reply>>,
    /// IDs of workers that are being deleted or moved to another account. They cannot be opened, so
    /// the left column leaves them out.
    pub(super) busy: HashSet<String>,
}

/// Status of a worker that has not answered yet.
const WORKING: &str = "working";

impl App {
    /// Tell the leader that owns this worker.
    pub(super) fn tell(&mut self, worker: &Worker, text: String) {
        let text = match worker.name.as_str() {
            "" => format!("[project {}] {text}", worker.project.display()),
            name => format!("[worker {name}] {text}"),
        };
        let reply = Reply { ok: true, text };
        let failed = match self.workers.waiting.remove(&worker.leader) {
            Some(tx) => tx.send(reply).err().map(|e| e.0),
            None => Some(reply),
        };
        if let Some(reply) = failed {
            let news = self.workers.news.entry(worker.leader.clone());
            news.or_default().push(reply.text);
        }
    }

    /// This leader is gone. Later news is kept until it asks again.
    pub(super) fn stop_waiting(&mut self, leader: &str) {
        self.workers.waiting.remove(leader);
    }

    /// A request that came in through the socket.
    pub fn request(&mut self, request: &Request, reply: Sender<Reply>) {
        let leader = &request.leader;
        let command = match command::parse(&request.args) {
            Ok(command) => command,
            Err(e) => return respond(&reply, Err(e)),
        };
        let delivery = match &command {
            Command::Wait => {
                match self.workers.news.remove(leader) {
                    Some(news) => respond(&reply, Ok(news.join("\n\n"))),
                    None => drop(self.workers.waiting.insert(leader.clone(), reply)),
                }
                return;
            }
            Command::Ask(worker, input, id) => {
                return self.asked(leader, worker.clone(), id.clone(), input.clone(), reply);
            }
            Command::AskOver(id) => return self.answered_there(id),
            Command::LeaderPlan(text) => {
                self.phone_plan(leader, text.clone());
                return respond(&reply, Ok(String::new()));
            }
            Command::Commit { name, .. } | Command::Pr { name, .. } => Some(name),
            Command::Deliver(name, _) => Some(name),
            Command::Push(name) | Command::Sync(name) | Command::Status(name) => Some(name),
            Command::Look(project, look) => {
                return self.look(leader, project, look.clone(), reply);
            }
            Command::Branch(name, branch) => {
                return match self.worker(leader, name) {
                    Ok(w) => self.switch_branch(w, branch.clone(), reply),
                    Err(e) => respond(&reply, Err(e)),
                };
            }
            Command::Move(project, what) => {
                return self.move_issues(leader, project, what.clone(), reply);
            }
            Command::Issue(project, draft) => {
                return self.propose_issue(leader, project, draft.clone(), reply);
            }
            Command::Change(project, change) => {
                return self.propose_change(leader, project, change.clone(), reply);
            }
            Command::Images(project, number) => {
                return self.images(leader, project, *number, reply);
            }
            Command::Fetch(project) => {
                return self.fetch(leader, project, reply);
            }
            Command::New(task) => {
                let task = task.clone();
                return self.propose_worker(leader, task, reply);
            }
            Command::Run(project, wish) => {
                return self.run_wish(leader, project, wish.clone(), reply);
            }
            Command::Check(project, check) => {
                return self.propose_check(leader, project, check.clone(), reply);
            }
            _ => None,
        };
        match delivery.map(|name| self.worker(leader, name)) {
            None => {
                let result = self.answer(leader, command);
                respond(&reply, result);
            }
            Some(Err(e)) => respond(&reply, Err(e)),
            Some(Ok(w)) if matches!(command, Command::Status(_)) => self.read_pr(w, reply),
            Some(Ok(w)) => self.propose_delivery(w, command, reply),
        }
    }

    fn answer(&mut self, leader: &str, command: Command) -> Result<String> {
        match command {
            Command::List => Ok(self.list(leader)),
            Command::Read(name) => {
                let worker = self.worker(leader, &name)?;
                let report = self.workers.reports.get(&worker.session_id);
                let text = report.map(|r| r.1.clone()).filter(|t| !t.is_empty());
                Ok(text.unwrap_or_else(|| "No answer yet.".into()))
            }
            Command::Send(name, text) => {
                let worker = self.worker(leader, &name)?;
                self.open_worker(&worker)?;
                let i = self.session_of(&worker).context("the worker is not open")?;
                let sent = self.sessions[i].queue(&text);
                Ok(match sent {
                    true => "Message sent.",
                    false => {
                        "Message held. Mandor sends it once the worker is ready: it is still \
starting, or its screen has a question or unsent text from the user."
                    }
                }
                .into())
            }
            Command::Stop(name) => {
                let worker = self.worker(leader, &name)?;
                let Some(i) = self.session_of(&worker) else {
                    bail!("worker {name} has already stopped");
                };
                self.sessions[i].stop();
                self.close_session(i);
                Ok(format!("Worker {name} stopped."))
            }
            Command::Limits(id, data) => {
                self.record_limits(leader, &id, &data)?;
                Ok(String::new())
            }
            Command::Hook(id, event, text) if id.is_empty() => {
                self.leader_heard(leader, &event, &text);
                Ok(String::new())
            }
            Command::Hook(id, event, text) => {
                self.heard(&id, &event, text);
                Ok(String::new())
            }
            _ => bail!("unknown command"),
        }
    }

    fn worker(&self, leader: &str, name: &str) -> Result<Worker> {
        let mut all = self.store.workers(leader).into_iter();
        let found = all.find(|w| w.name == name);
        found.with_context(|| format!("worker {name} does not exist"))
    }

    /// Between a message and its answer.
    pub(super) fn working(&self, w: &Worker) -> bool {
        let alive = self.session_of(w).is_some_and(|i| self.sessions[i].alive());
        let report = self.workers.reports.get(&w.session_id);
        alive && report.is_some_and(|r| r.0 == WORKING)
    }

    pub(super) fn session_of(&self, worker: &Worker) -> Option<usize> {
        let id = Some(&worker.session_id);
        self.sessions.iter().position(|s| s.worker.as_ref() == id)
    }

    /// Workers that are not approved yet.
    pub(super) fn proposed(&self) -> impl Iterator<Item = &Worker> {
        let new = self
            .inbox
            .iter()
            .filter(|p| p.starts_worker() || p.creates_git());
        new.map(|p| &p.worker)
    }

    /// Workers with a running session, plus those still waiting for approval.
    pub(super) fn open_workers(&self, leader: &str) -> Vec<Worker> {
        let mut open = self.store.workers(leader);
        open.retain(|w| self.session_of(w).is_some_and(|i| self.sessions[i].alive()));
        open.extend(self.proposed().cloned());
        open
    }

    fn list(&self, leader: &str) -> String {
        let mut lines = Vec::new();
        for w in self.store.workers(leader) {
            let session = self.session_of(&w).map(|i| &self.sessions[i]);
            let report = self.workers.reports.get(&w.session_id);
            let status = match (session.filter(|s| s.alive()), report) {
                (None, _) => "stopped",
                (Some(s), _) if s.attention => "needs the user's answer on its screen",
                (_, Some((status, _))) => status,
                (_, None) => "open",
            };
            let (folder, branch) = (w.worktree.display(), w.branch_label());
            let account = &w.account;
            let earlier = match w.earlier.is_empty() {
                true => String::new(),
                false => format!(", earlier branches {}", w.earlier.join(" ")),
            };
            lines.push(format!(
                "{} [{status}] account {account}, branch {branch}{earlier}, {folder}",
                w.name
            ));
        }
        for w in self.proposed().filter(|w| w.leader == leader) {
            lines.push(format!("{} [waiting for approval]", w.name));
        }
        if lines.is_empty() {
            return "No workers yet.".into();
        }
        lines.join("\n")
    }

    /// Open a worker session without leaving the session being viewed.
    pub(super) fn open_worker(&mut self, worker: &Worker) -> Result<()> {
        if let Some(i) = self.session_of(worker) {
            if self.sessions[i].alive() {
                return Ok(());
            }
            self.close_session(i);
        }
        let spec = self.store.worker_spec(worker, false)?;
        self.open_behind(&spec)
    }

    pub(super) fn heard(&mut self, id: &str, event: &str, text: String) {
        if event != "Notification" {
            self.questions_over("", id);
        }
        let Some(worker) = self.store.worker_by_id(id).cloned() else {
            return;
        };
        if let Some(i) = self.session_of(&worker) {
            self.sessions[i].message = text.clone();
            self.sessions[i].attention = matches!(event, "Notification" | "StopFailure");
            self.sessions[i].heard(event);
        }
        let report = self.workers.reports.entry(id.into()).or_default();
        match event {
            "Stop" => {
                *report = ("done, waiting for a message".into(), text.clone());
                self.finished(&worker.name, Place::Worker(id.into()));
                self.tell(&worker, format!("Finished answering:\n{text}"));
            }
            "StopFailure" => {
                report.0 = "stopped by an error".into();
                let news = say!("{} stopped by an error", worker.name);
                self.add_news(news, true, Place::Worker(id.into()));
                let offered = self.failed(worker.clone(), &worker.account, &text);
                let next = match offered {
                    true => " The user is asked whether to move it to another account.",
                    false => "",
                };
                if !offered {
                    let place = Place::Worker(id.into());
                    let leader = &self.store.leader_title(&worker.leader);
                    self.alerts.add(Kind::Question, leader, &worker.name, place);
                }
                self.tell(&worker, format!("Stopped by an error: {text}{next}"));
            }
            "Notification" => {
                let leader = &self.store.leader_title(&worker.leader);
                let place = Place::Worker(id.into());
                self.alerts.add(Kind::Question, leader, &worker.name, place);
                self.tell(&worker, format!("Needs the user's answer: {text}"));
            }
            _ => report.0 = WORKING.into(),
        }
    }
}
