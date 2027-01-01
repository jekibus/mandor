//! The GIT and FILE tabs in the right column.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::Result;
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::Position;

use super::{App, Popup};
use crate::desk::Desk;
use crate::files::{self, Buttons, Click, Hits, Mode, Page, Place, Status, Tab, Timer, Tree};
use crate::language;
use crate::search::{self, Entry, Search};

/// The most file names shown when file contents are searched too.
const NAMES: usize = 20;

#[derive(Default)]
pub(super) struct Folder {
    pub(super) status: Option<Status>,
    tree: Tree,
    error: Option<String>,
    timers: HashMap<Tab, Timer>,
    /// First visible line in each tab.
    first: HashMap<Tab, usize>,
    /// Files checked in the GIT tab.
    picked: HashSet<String>,
}

impl Folder {
    /// Only the ones that still have changes.
    pub(super) fn picked_paths(&self) -> Vec<String> {
        let changes = self.status.iter().flat_map(|s| &s.changes);
        let paths = changes.map(|c| c.path.clone());
        paths.filter(|p| self.picked.contains(p)).collect()
    }

    fn pick(&mut self, path: Option<String>) {
        match path {
            Some(path) => {
                if !self.picked.remove(&path) {
                    self.picked.insert(path);
                }
            }
            None => {
                let changes = self.status.iter().flat_map(|s| &s.changes);
                let all: HashSet<_> = changes.map(|c| c.path.clone()).collect();
                let full = all.is_subset(&self.picked);
                self.picked = if full { HashSet::new() } else { all };
            }
        }
    }
}

#[derive(Default)]
pub struct Files {
    pub tab: Tab,
    pub(super) folders: HashMap<Place, Folder>,
    hits: Hits,
    /// Images and PDFs that were clicked and are not open yet.
    pub(super) opening: HashSet<PathBuf>,
}

impl App {
    /// Folder of the open session: the worker's worktree, or the leader's selected project.
    pub(super) fn place(&self) -> Option<Place> {
        let s = self.sessions.get(self.active)?;
        if let Some(w) = s.worker.as_ref().and_then(|id| self.store.worker_by_id(id)) {
            let from = if w.local { "heads" } else { "remotes/origin" };
            return Some(Place {
                dir: w.worktree.clone(),
                base: w.base.as_ref().map(|b| format!("refs/{from}/{b}")),
            });
        }
        let projects = self.store.projects(s.leader.as_ref()?);
        let chosen = projects.iter().find(|p| **p == self.github.page.0);
        let dir = chosen.or(projects.first())?.clone();
        Some(Place { dir, base: None })
    }

    pub(super) fn projects(&self) -> Vec<PathBuf> {
        let leader = self.sessions.get(self.active);
        let leader = leader.and_then(|s| s.leader.as_ref());
        leader.map_or(Vec::new(), |l| self.store.projects(l))
    }

    /// Draw the tabs, and their content unless it is not a file tab. `false` if nothing was drawn below.
    pub(super) fn draw_files(&mut self, f: &mut Frame) -> bool {
        self.files.hits = Hits::default();
        let area = self.areas.right;
        let place = self.place().filter(|_| !area.is_empty());
        let Some(place) = place.filter(|_| self.files.tab.lists_files()) else {
            return false;
        };
        let tab = self.files.tab;
        self.load_folder(&place, tab);
        let projects = self.projects();
        let shown = self.desk().and_then(|d| d.shown(&place));
        let folder = self.files.folders.entry(place.clone()).or_default();
        let first = folder.first.entry(tab).or_default();
        let base = place.base.as_deref();
        let base = base.and_then(|b| {
            let local = b.strip_prefix("refs/heads/");
            local.or(b.strip_prefix("refs/remotes/origin/"))
        });
        let own = projects.contains(&place.dir) && tab == Tab::Git;
        let buttons = own.then(|| Buttons {
            picked: &folder.picked,
            note: self.git.note(&place.dir),
            busy: self.git.busy(&place.dir),
        });
        let page = Page {
            projects: &projects,
            project: &place.dir,
            base,
            status: folder.status.as_ref().filter(|_| tab == Tab::Git),
            tree: (tab == Tab::File).then_some(&folder.tree),
            error: folder.error.as_deref(),
            shown: shown.as_deref(),
            buttons,
            opening: &self.files.opening,
        };
        files::draw(f, area, &page, first, &mut self.files.hits);
        true
    }

    /// The tabs are drawn last, over the column title.
    pub(super) fn draw_tabs(&mut self, f: &mut Frame) {
        if self.areas.right.is_empty() || self.place().is_none() {
            return;
        }
        let hits = files::tabs(f, self.areas.right, self.files.tab);
        self.files.hits.0.extend(hits.0);
    }

    pub(super) fn load_folder(&mut self, place: &Place, tab: Tab) {
        let folder = self.files.folders.entry(place.clone()).or_default();
        if !folder.timers.entry(tab).or_default().start() {
            return;
        }
        let place = place.clone();
        let job = move || {
            let result = match tab {
                Tab::File => files::list(&place).map(Found::Tree),
                _ => files::status(&place).map(Found::Status),
            };
            (result, place)
        };
        self.work(job, move |app, (result, place): (Result<Found>, Place)| {
            let folder = app.files.folders.entry(place).or_default();
            folder.timers.entry(tab).or_default().finish();
            folder.error = result.as_ref().err().map(language::error);
            match result {
                Ok(Found::Tree(paths)) => folder.tree.fill(paths),
                Ok(Found::Status(status)) => {
                    let still = |p: &String| status.changes.iter().any(|c| c.path == *p);
                    folder.picked.retain(still);
                    folder.status = Some(status);
                }
                Err(_) => {}
            }
        });
    }

    /// `None` if the click was not on the tabs or the file list.
    pub(super) fn files_mouse(&mut self, kind: MouseEventKind, pos: Position) -> Option<bool> {
        let hit = self.files.hits.at(pos);
        let down = matches!(kind, MouseEventKind::Down(_));
        if let Some(Click::Tab(tab)) = hit.as_ref().filter(|_| down) {
            self.files.tab = *tab;
            return Some(true);
        }
        let tab = self.files.tab;
        let place = self.place().filter(|_| tab.lists_files())?;
        let folder = self.files.folders.entry(place.clone()).or_default();
        let first = folder.first.entry(tab).or_default();
        match kind {
            MouseEventKind::ScrollUp => *first = first.saturating_sub(1),
            // The lower limit is enforced when drawing.
            MouseEventKind::ScrollDown => *first += 1,
            MouseEventKind::Down(MouseButton::Right) => match hit {
                Some(Click::Change(path) | Click::Pick(path)) => {
                    self.change_menu(place.dir, &path, pos);
                }
                _ => return Some(false),
            },
            MouseEventKind::Down(_) => match hit {
                Some(Click::Pick(path)) => folder.pick(Some(path)),
                Some(Click::PickAll) => folder.pick(None),
                Some(Click::Folder(path)) => folder.tree.toggle(path),
                Some(Click::Refresh) => {
                    folder.timers.entry(tab).or_default().hurry();
                    self.all_files().for_each(|f| f.timer.hurry());
                    let desks = self.center.desks.values_mut();
                    desks
                        .flat_map(Desk::histories)
                        .for_each(|h| h.timer.hurry());
                }
                Some(Click::Find) => self.popups.push(Popup::Search(Search::files())),
                Some(Click::Project(path)) => self.github.page.0 = path,
                Some(Click::Change(path)) => self.open_file(path, Mode::Diff),
                Some(Click::File(path)) => self.open_file(path, Mode::Full),
                Some(Click::Tab(_)) | None => return Some(false),
                Some(click) => self.git_click(place, click),
            },
            _ => return Some(false),
        }
        Some(true)
    }
}

impl App {
    /// Files of the open session, loaded first if the `[FILE]` tab was never opened.
    pub(super) fn found_files(&self, query: &str) -> Vec<Entry> {
        let folder = self.place().and_then(|p| self.files.folders.get(&p));
        let paths = folder.map_or(&[][..], |f| &f.tree.paths);
        let mut found = search::files(paths, query);
        // Enter must not open a result of the previous search text.
        let asked = self.texts.asked.as_ref().map(|a| &a.1);
        if let Some(query) = self.text_query().filter(|q| asked == Some(q)) {
            // File contents stay visible even when many names match.
            found.truncate(NAMES);
            let hits = self.texts.hits.iter();
            found.extend(hits.map(|hit| search::text(hit, &query)));
        }
        found
    }

    /// A file was just saved, so fetch the list again.
    pub(super) fn refresh_folders(&mut self) {
        let folders = self.files.folders.values_mut();
        let timers = folders.flat_map(|f| f.timers.values_mut());
        timers.for_each(Timer::hurry);
        self.all_files().for_each(|f| f.timer.hurry());
    }

    pub(super) fn clear_picked(&mut self, dir: &Path) {
        let folders = self.files.folders.iter_mut();
        let here = folders.filter(|(place, _)| place.dir == dir);
        here.for_each(|(_, folder)| folder.picked.clear());
    }

    pub(super) fn load_files(&mut self) {
        if let Some(place) = self.place() {
            self.load_folder(&place, Tab::File);
        }
    }
}

enum Found {
    Status(Status),
    Tree(Vec<String>),
}
