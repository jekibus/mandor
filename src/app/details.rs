//! Collects what the `[DETAILS]` tab shows, and handles its clicks.

use std::path::Path;

use crossterm::event::MouseEventKind;
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};

use super::center::key;
use super::runs::RunList;
use super::{App, Popup};
use crate::claude;
use crate::columns::Status;
use crate::details::{self, Click, Page, Report};
use crate::files::Tab;
use crate::github::Kind;
use crate::limits;
use crate::panel::{List, tone};
use crate::session::Session;
use crate::store::Worker;
use crate::text::{clip, short_path};

#[derive(Default)]
pub(super) struct Details {
    hits: Vec<(Click, Rect)>,
    /// The first visible line, and the session it belongs to.
    first: (String, usize),
    pub(super) runs: RunList,
}

pub(super) fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

impl App {
    pub(super) fn draw_details(&mut self, f: &mut Frame) {
        let area = self.areas.right;
        let Some(s) = self.sessions.get(self.active).filter(|_| !area.is_empty()) else {
            return;
        };
        let (id, leader) = (s.worker.clone(), s.leader.clone());
        let worker = id.and_then(|id| self.store.worker_by_id(&id).cloned());
        self.find_report();
        let mut page = Page::new(area);
        self.about_session(&mut page);
        let account = match &leader {
            Some(leader) => self.store.leader_account(leader),
            None => worker.as_ref().map(|w| w.account.clone()),
        };
        if let Some(account) = account {
            let mut line = vec![Span::raw(format!("{account}  "))];
            line.extend(limits::numbers(&self.limits.get(&account)));
            page.head("ACCOUNT", "[ACCOUNT]", Click::Account);
            page.line(line);
        }
        if let Some(w) = &worker {
            let own = |a: &Worker| a.session_id == w.session_id;
            self.waiting_here(&mut page, own);
            self.issues_part(&mut page, w);
            self.branch_part(&mut page, w);
            self.pr_part(&mut page, w);
        } else if let Some(leader) = &leader {
            self.waiting_here(&mut page, |a| a.leader == *leader);
            self.runs_part(&mut page, leader);
            self.workers_part(&mut page, leader);
        }
        let s = &self.sessions[self.active];
        if let Some(text) = &s.report {
            page.report(text);
        }
        page.title("FOLDER");
        page.text(
            &short_path(&s.cwd, self.store.home(), usize::MAX),
            Style::new(),
        );
        let key = key(s);
        let first = &mut self.details.first;
        if first.0 != key {
            *first = (key, 0);
        }
        self.details.hits = page.draw(f, area, &mut first.1);
    }

    pub(super) fn clear_details(&mut self) {
        self.details.hits.clear();
    }

    /// Name, status, and since when it has been waiting.
    fn about_session(&self, page: &mut Page) {
        let s = &self.sessions[self.active];
        let status = Status::of(s);
        match s.leader {
            Some(_) => page.name(&s.name, "[RENAME]", Click::Rename),
            None => page.text(&s.name, Style::new().bold()),
        }
        page.text(&status.text(page.width), status.style());
        page.text(&s.info().title, Style::new());
    }

    fn waiting_here(&self, page: &mut Page, wanted: impl Fn(&Worker) -> bool) {
        let all = self.inbox.iter().enumerate();
        let mut all = all.filter(|(_, p)| wanted(&p.worker)).peekable();
        if all.peek().is_none() {
            return;
        }
        let leader = self.sessions[self.active].leader.is_some();
        page.title("WAITING FOR YOU");
        for (i, p) in all {
            let text = match leader && !p.about_leader() {
                true => format!("{} {}", p.title(), p.label()),
                false => p.title().into(),
            };
            page.button(&text, "[OPEN]", Click::Proposal(i));
        }
    }

    fn issues_part(&mut self, page: &mut Page, w: &Worker) {
        let Some(issues) = w.issues.as_ref().filter(|i| !i.numbers.is_empty()) else {
            return;
        };
        page.title("ISSUES");
        let list = self.list_of(&issues.project, Kind::Issues);
        for number in &issues.numbers {
            // Only open issues are in the list.
            let item = list.items().iter().find(|i| i.number == *number);
            let number = format!("#{number} ");
            let room = page.width.saturating_sub(number.len());
            let title = match item {
                Some(item) => Span::raw(clip(&item.title, room)),
                None if list.items.is_some() => Span::raw("not in the open list").dim(),
                None => Span::raw(""),
            };
            let number = Span::styled(number, Color::LightCyan);
            page.line(vec![number, title]);
            if let Some((text, kind)) = item.and_then(|i| i.status.as_ref()) {
                let text = clip(text, page.width.saturating_sub(2));
                page.line(Line::styled(format!("  {text}"), tone(*kind)));
            }
        }
    }

    fn branch_part(&mut self, page: &mut Page, w: &Worker) {
        page.title("BRANCH");
        let mut text = w.branch_label();
        if let Some(base) = &w.base {
            text += &format!(" from {base}");
        }
        page.text(&text, Style::new());
        if let Some(place) = self.place() {
            self.load_folder(&place, Tab::Git);
            let folder = self.files.folders.get(&place);
            if let Some(status) = folder.and_then(|f| f.status.as_ref()) {
                let files = count(status.changes.len(), "file");
                let text = match status.commits {
                    Some(n) => format!("{} · {files} changed", count(n, "commit")),
                    None => format!("{files} changed"),
                };
                page.line(text);
            }
        }
        if !w.earlier.is_empty() {
            page.text(
                &format!("earlier: {}", w.earlier.join(", ")),
                Style::new().dim(),
            );
        }
    }

    /// Open PRs from the branches of this worker.
    fn pr_part(&mut self, page: &mut Page, w: &Worker) {
        if w.local {
            return;
        }
        page.title("PR");
        let list = self.list_of(&w.project, Kind::Prs);
        let all = list.items().iter();
        let own = |b: &String| w.holds(b);
        let mut own = all
            .filter(|i| i.branch.as_ref().is_some_and(own))
            .peekable();
        if own.peek().is_none() {
            let text = match (&list.items, &list.error) {
                (Some(_), _) => "No open PR.",
                (None, Some(_)) => "GitHub could not be read.",
                (None, None) => "Loading...",
            };
            return page.line(Line::from(text).dim());
        }
        for item in own {
            page.text(&format!("#{} {}", item.number, item.title), Style::new());
            if let Some((text, kind)) = &item.status {
                page.text(text, tone(*kind));
            }
        }
    }

    fn workers_part(&self, page: &mut Page, leader: &str) {
        let workers = self.store.workers(leader);
        let session = |w: &Worker| self.session_of(w).map(|i| &self.sessions[i]);
        let session = |w: &Worker| session(w).filter(|s| s.alive());
        let open = workers.iter().filter(|w| session(w).is_some()).count();
        let all = self.store.leaders();
        let max = all.iter().find(|l| l.name == leader);
        let max = max.map_or(0, |l| l.max_workers);
        page.title(&format!("WORKERS {open} open, at most {max}"));
        if workers.is_empty() {
            page.line(Line::from("None yet.").dim());
        }
        for w in workers {
            let status = session(&w).map_or(Status::stopped(), Status::of);
            page.worker(&w.name, &status, w.session_id.clone());
        }
        page.head("PROJECTS", "[ACCOUNTS]", Click::Allowed);
        for path in self.store.projects(leader) {
            let accounts = self.store.worker_accounts(leader, &path);
            page.project(&name(&path), &accounts.join(" "));
        }
    }

    /// A list of the `[GITHUB]` tab, fetched on the same schedule.
    fn list_of(&mut self, project: &Path, kind: Kind) -> &List {
        let page = (project.to_path_buf(), kind);
        if self.items_of(&page).stale(false) {
            self.load(&page);
        }
        self.items_of(&page)
    }

    /// Mandor only hears new answers, so read the last one from the conversation once.
    fn find_report(&mut self) {
        let home = self.store.home().to_path_buf();
        let s = &mut self.sessions[self.active];
        if s.report.is_some() || std::mem::replace(&mut s.searched, true) {
            return;
        }
        let (cwd, wanted) = (s.cwd.clone(), key(s));
        let worker = s.worker.as_ref().and_then(|id| self.store.worker_by_id(id));
        let leader = s.leader.as_ref().and_then(|l| self.store.leader_account(l));
        let Some(account) = worker.map(|w| w.account.clone()).or(leader) else {
            return;
        };
        let job = move || claude::last_answer(&home, &account, &cwd);
        self.work(job, move |app, text| {
            let mut all = app.sessions.iter_mut();
            if let Some(s) = all.find(|s: &&mut Session| key(s) == wanted)
                && s.report.is_none()
            {
                s.report = text;
            }
        });
    }

    /// `None` if this tab is not shown.
    pub(super) fn details_mouse(&mut self, kind: MouseEventKind, pos: Position) -> Option<bool> {
        if self.files.tab != Tab::Details {
            return None;
        }
        let first = &mut self.details.first.1;
        match kind {
            MouseEventKind::ScrollUp => *first = first.saturating_sub(1),
            // The lower limit is enforced when drawing.
            MouseEventKind::ScrollDown => *first += 1,
            MouseEventKind::Down(_) => match details::at(&self.details.hits, pos) {
                Some(Click::Proposal(i)) => self.show_proposal(i),
                Some(Click::Worker(id)) => self.open_owner(&id),
                // Swallowed, because the lines just moved under the mouse.
                Some(Click::Run(..) | Click::ShowRun(..)) if !self.details.runs.settled() => {}
                Some(Click::Rename) => self.ask_rename(),
                Some(Click::Account) => self.ask_account(self.active),
                Some(Click::Allowed) => self.ask_allowed(),
                Some(Click::Runs) => self.details.runs.toggle(),
                Some(Click::Run(project, name)) => self.toggle_run(&project, &name),
                Some(Click::DeleteRun(project, name)) => self.ask_delete_run(&project, &name),
                Some(Click::ShowRun(project, name)) => self.show_run(&project, &name),
                Some(Click::Report) => {
                    let s = self.sessions.get(self.active);
                    let report = s.and_then(|s| Some(Report::new(&s.name, s.report.as_ref()?)));
                    self.popups.extend(report.map(Popup::Report));
                }
                None => return Some(false),
            },
            _ => return Some(false),
        }
        Some(true)
    }
}
