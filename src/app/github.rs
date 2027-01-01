//! Right column: issue and PR lists, requests to the leader, and read requests from the leader.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use anyhow::{Result, anyhow, bail};
use crossterm::event::MouseEventKind;
use ratatui::Frame;
use ratatui::layout::Position;

use super::App;
use super::jobs::respond;
use super::popup::Popup;
use crate::files::Tab;
use crate::github::{self, Item, Kind, Look, Source};
use crate::ipc::Reply;
use crate::language::t;
use crate::panel::{self, Click, Hits, List, Mark};
use crate::search::{Entry, Search, Target};
use crate::session::Input;
use crate::store::Worker;
use crate::worker::fetch::fetch;

/// The project and list being shown.
type Page = (PathBuf, Kind);

#[derive(Default)]
pub struct GitHub {
    pub source: Source,
    lists: HashMap<Page, List>,
    pub page: Page,
    hits: Hits,
    /// The page that was visible at the last draw.
    shown: Option<Page>,
}

const PLAN: &str = "Read each one with Mandor's `issue read`, check the related code, then give me \
a plan: what to change, the risks, and how to split it into workers. Use as few workers as \
possible, because each one is expensive: easy or related issues share one worker. If I really have to choose \
something, ask me with AskUserQuestion in the same turn, also when the plan goes in a file. Wait for \
my agreement before proposing workers. Answer in the language of the issues.";

const REVIEW: &str = "Read each one with Mandor's `pr read` and `pr diff`, and check the related \
code. Then report to me: bugs, risks, missing tests, and whether it is ready to merge. Do not \
propose workers. Answer in the language of the PRs.";

const FIX: &str = "Read each one with Mandor's `pr read`, `pr diff`, and `pr log`, and check the \
related code. Then give me a plan to fix failed CI, conflicts, and review comments, or tell me that \
nothing needs fixing. Wait for my agreement before giving work to workers. If a worker \
already has the PR's branch, use it. Otherwise propose one with `worker new --pr`. \
Answer in the language of the PRs.";

impl App {
    /// Right column for a leader or one of its workers. `false` if it shows something else.
    pub(super) fn draw_github(&mut self, f: &mut Frame) -> bool {
        self.github.hits = Hits::default();
        let shown = self.github.shown.take();
        let area = self.areas.right;
        let session = self.sessions.get(self.active);
        let leader = session.and_then(|s| self.leader_of(s));
        let leader = leader.filter(|_| self.files.tab == Tab::GitHub);
        let projects = leader.map_or(Vec::new(), |l| self.store.projects(l));
        let Some(first) = projects.first() else {
            return false;
        };
        if area.is_empty() {
            return true;
        }
        if !projects.contains(&self.github.page.0) {
            self.github.page.0 = first.clone();
        }
        let page = self.github.page.clone();
        let opened = shown.as_ref() != Some(&page);
        self.github.shown = Some(page.clone());
        if self.items_of(&page).stale(opened) {
            self.load(&page);
        }
        let status = self.store.status(&page.0).cloned();
        let marks = self.marks(&page);
        let list = self.github.lists.entry(page.clone()).or_default();
        list.status = status;
        list.marks = marks;
        let marks = &list.marks;
        list.checked
            .retain(|n| !marks.get(n).is_some_and(Mark::locked));
        self.github.hits = panel::draw(f, area, &projects, &page, list);
        true
    }

    pub(super) fn items_of(&mut self, page: &Page) -> &mut List {
        self.github.lists.entry(page.clone()).or_default()
    }

    /// The list being shown.
    fn current(&mut self) -> &mut List {
        self.items_of(&self.github.page.clone())
    }

    /// Fetch from GitHub in another thread.
    pub(super) fn load(&mut self, page: &Page) {
        if !self.items_of(page).start() {
            return;
        }
        let (fetch, page) = (self.github.source.list, page.clone());
        let job = move || (fetch(&page.0, page.1), page);
        self.work(job, |app, (result, page)| {
            app.items_of(&page).finish(result)
        });
    }

    pub(super) fn right_mouse(&mut self, kind: MouseEventKind, pos: Position) -> bool {
        if self.github.shown.is_none() {
            return false;
        }
        match kind {
            MouseEventKind::ScrollUp => {
                let list = self.current();
                list.first = list.first.saturating_sub(1);
            }
            // The lower limit is enforced when drawing.
            MouseEventKind::ScrollDown => self.current().first += 1,
            MouseEventKind::Down(_) => match self.github.hits.at(pos) {
                Some(click) => {
                    if let Err(e) = self.panel_click(click) {
                        self.notice(&e);
                    }
                }
                None => return false,
            },
            _ => return false,
        }
        true
    }

    fn panel_click(&mut self, click: Click) -> Result<()> {
        match click {
            Click::Project(path) => self.github.page.0 = path,
            Click::Tab(kind) => self.github.page.1 = kind,
            Click::Toggle(number) => self.toggle_item(number),
            Click::Find => self.popups.push(Popup::Search(Search::items())),
            Click::Status => self.popups.push(Popup::Search(Search::statuses())),
            Click::More => self.current().more += 1,
            Click::Busy => {
                let list = self.current();
                list.all_busy = !list.all_busy;
            }
            Click::Refresh => self.load(&self.github.page.clone()),
            Click::Plan => {
                let issues: Vec<u64> = self.current().checked.iter().copied().collect();
                let leader = self.ask_leader("Plan these GitHub issues", PLAN)?;
                let project = self.github.page.0.clone();
                self.store.plan(&leader, &project, &issues)?;
            }
            Click::Review => {
                self.ask_leader("Review these GitHub pull requests", REVIEW)?;
            }
            Click::Fix => {
                self.ask_leader("Plan fixes for these GitHub pull requests", FIX)?;
            }
            Click::NewPr => self.ask_pull(self.github.page.0.clone()),
            Click::Merge => {
                let checked = &self.current().checked;
                let Some(number) = checked.first().copied().filter(|_| checked.len() == 1) else {
                    bail!("Check exactly one PR to merge.");
                };
                self.ask_merge(self.github.page.0.clone(), number);
            }
        }
        Ok(())
    }

    /// Check an issue or PR. An issue in progress opens its worker or proposal instead.
    pub(super) fn toggle_item(&mut self, number: u64) {
        let (project, kind) = self.github.page.clone();
        if kind == Kind::Issues
            && let Some(id) = self.issue_owners(&project, number).first()
        {
            let id = id.session_id.clone();
            return self.open_owner(&id);
        }
        self.current().toggle(number);
    }

    /// Workers for this issue, of all leaders, with those that are open or proposed first. Once a
    /// worker stopped, only the board knows whether the work goes on.
    fn issue_owners(&self, project: &Path, number: u64) -> Vec<&Worker> {
        let list = self.github.lists.get(&(project.into(), Kind::Issues));
        let goes_on = list.is_none_or(|l| l.in_progress(number));
        let saved = self.store.all_workers().iter();
        let all = saved.chain(self.proposed());
        let mut all: Vec<_> = all.filter(|w| w.works_on(project, number)).collect();
        all.retain(|w| goes_on || self.is_active(w));
        all.sort_by_key(|w| !self.is_active(w));
        all
    }

    /// Open, or waiting for approval.
    fn is_active(&self, worker: &Worker) -> bool {
        let id = &worker.session_id;
        self.session_of(worker).is_some() || self.proposed().any(|p| p.session_id == *id)
    }

    fn marks(&self, (project, kind): &Page) -> HashMap<u64, Mark> {
        let list = self.github.lists.get(&(project.clone(), *kind));
        let items = list.into_iter().flat_map(|l| l.items());
        let mark = |item: &Item| {
            let number = item.number;
            let owners = self.issue_owners(project, number);
            let mark = match owners.first() {
                Some(w) => {
                    let more = match owners.len() {
                        1 => String::new(),
                        count => format!(" +{}", count - 1),
                    };
                    let state = if self.is_active(w) { "" } else { t(" stopped") };
                    Mark::Worker(format!("{}{more}{state}", w.name))
                }
                None if self.store.planned(project, number) => Mark::Planned,
                None => return None,
            };
            Some((number, mark))
        };
        match kind {
            Kind::Issues => items.filter_map(mark).collect(),
            Kind::Prs => HashMap::new(),
        }
    }

    /// Show only issues with this status, also the next time Mandor opens.
    pub(super) fn pick_status(&mut self, status: Option<String>) {
        let project = self.github.page.0.clone();
        if let Err(e) = self.store.set_status(&project, status) {
            self.notice(&e);
        }
        let list = self.current();
        (list.first, list.more) = (0, 0);
    }

    /// Content of the status popup.
    pub(super) fn status_entries(&self) -> Vec<Entry> {
        let Some(list) = self.github.lists.get(&self.github.page) else {
            return Vec::new();
        };
        let all = (None, list.items().len());
        let each = list.statuses().into_iter().map(|(name, n)| (Some(name), n));
        let entry = |(status, count): (Option<String>, usize)| Entry {
            text: format!("{} ({count})", panel::status_name(status.as_deref())),
            target: Target::Status(status),
        };
        [all].into_iter().chain(each).map(entry).collect()
    }

    /// Content of the issue or PR search popup.
    pub(super) fn item_entries(&self) -> Vec<Entry> {
        let list = self.github.lists.get(&self.github.page);
        let all = list.into_iter().flat_map(|l| l.items());
        let entry = |i: &Item| Entry {
            text: match i.who.is_empty() {
                true => format!("#{} {}", i.number, i.title),
                false => format!("#{} {} ({})", i.number, i.title, i.who.join(", ")),
            },
            target: Target::Item(i.number),
        };
        all.map(entry).collect()
    }

    /// Ask the leader to do something for the checked issue or PR, and show it. Returns its name.
    fn ask_leader(&mut self, what: &str, how: &str) -> Result<String> {
        let page = self.github.page.clone();
        if self.current().checked.is_empty() {
            bail!("Check at least one item first.");
        }
        let session = self.sessions.get(self.active);
        let name = session.and_then(|s| self.leader_of(s));
        let name = name.unwrap_or_default().to_string();
        let mut all = self.sessions.iter();
        let i = all.position(|s| s.leader.as_ref() == Some(&name));
        let i = i.ok_or_else(|| anyhow!("Leader {name} is closed. Open it first."))?;
        let list = self.github.lists.entry(page.clone()).or_default();
        let session = &mut self.sessions[i];
        // Enter must not answer a dialog, or send text the user has not finished.
        let input = session.screen().input();
        match input {
            _ if !session.alive() => bail!("The leader has stopped. Reopen it first."),
            Input::Empty => {}
            Input::Draft => bail!("The leader's input box has text. Send or clear it first."),
            Input::Hidden => bail!("The leader is not ready. Check its screen first."),
        }
        let numbers: Vec<_> = list.checked.iter().map(|n| format!("#{n}")).collect();
        let numbers = numbers.join(", ");
        let project = page.0.file_name().unwrap_or_default().to_string_lossy();
        // The title is left out, because someone else wrote it.
        session.queue(&format!("{what} of project {project}: {numbers}. {how}"));
        list.checked.clear();
        if i != self.active {
            self.select(i);
        }
        Ok(name)
    }

    /// A read request from the leader. Only for its own projects.
    pub(super) fn look(&self, leader: &str, project: &str, look: Look, reply: Sender<Reply>) {
        match self.store.project_path(leader, project) {
            Err(e) => respond(&reply, Err(e)),
            Ok(path) => {
                let job = move || github::look(&path, &look);
                self.work(job, move |_, result| respond(&reply, result));
            }
        }
    }

    /// Get the latest remote branches for the leader, whose own sandbox cannot reach GitHub.
    pub(super) fn fetch(&self, leader: &str, project: &str, reply: Sender<Reply>) {
        match self.store.project_path(leader, project) {
            Err(e) => respond(&reply, Err(e)),
            Ok(path) => {
                let job = move || fetch(&path);
                self.work(job, move |_, result| respond(&reply, result));
            }
        }
    }
}
