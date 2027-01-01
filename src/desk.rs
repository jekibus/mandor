//! Tabs of one session in the center column, in one or two rows.

mod tab;

use std::path::Path;
use std::time::Instant;

pub use self::tab::{FileTab, HistoryTab, Running, Tab, Term};
use crate::files::{Mode, Place};
use crate::language::say;

pub const TOP: usize = 0;
pub const BOTTOM: usize = 1;

#[derive(Default)]
pub struct Pane {
    pub tabs: Vec<Tab>,
    pub active: usize,
}

impl Pane {
    pub fn current(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    pub fn current_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    fn push(&mut self, tab: Tab) {
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
    }

    fn remove(&mut self, i: usize) -> Tab {
        let tab = self.tabs.remove(i);
        if self.active > i || self.active == self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        tab
    }
}

pub struct Desk {
    pub panes: [Pane; 2],
    pub split: bool,
    /// The row with the typing focus.
    pub focus: usize,
    /// Since when its session has been gone. A reopened session gets its tabs back.
    pub gone: Option<Instant>,
}

impl Default for Desk {
    fn default() -> Self {
        let top = Pane {
            tabs: vec![Tab::Claude],
            active: 0,
        };
        Self {
            panes: [top, Pane::default()],
            split: false,
            focus: TOP,
            gone: None,
        }
    }
}

impl Desk {
    /// Has the typing focus.
    pub fn focused(&mut self) -> Option<&mut Tab> {
        self.panes[self.focus].current_mut()
    }

    /// Claude is visible and has the typing focus.
    pub fn show_claude(&mut self) {
        self.panes[TOP].active = 0;
        self.focus = TOP;
    }

    /// A newly opened tab goes below, so that Claude stays visible above.
    pub fn add(&mut self, tab: Tab) {
        if !self.split {
            self.split = true;
            self.show_claude();
        }
        self.panes[BOTTOM].push(tab);
    }

    pub fn add_to(&mut self, pane: usize, tab: Tab) {
        match self.split {
            true => self.panes[pane].push(tab),
            false => self.add(tab),
        }
    }

    pub fn close(&mut self, pane: usize, i: usize) {
        if self.panes[pane].tabs.get(i).is_some_and(|t| !t.fixed()) {
            self.panes[pane].remove(i);
            self.tidy();
        }
    }

    /// An empty bottom row is closed.
    fn tidy(&mut self) {
        if self.panes[BOTTOM].tabs.is_empty() {
            self.split = false;
            self.focus = TOP;
        }
    }

    /// Split in two. The open tab moves down, unless it is Claude.
    pub fn split(&mut self) {
        self.split = true;
        self.shift(TOP);
    }

    /// Join back into one row.
    pub fn unsplit(&mut self) {
        let mut below = std::mem::take(&mut self.panes[BOTTOM]);
        if self.focus == BOTTOM && !below.tabs.is_empty() {
            self.panes[TOP].active = self.panes[TOP].tabs.len() + below.active;
        }
        self.panes[TOP].tabs.append(&mut below.tabs);
        self.tidy();
    }

    /// Move the open tab to the other row.
    pub fn shift(&mut self, from: usize) {
        let pane = &mut self.panes[from];
        if pane.current().is_none_or(Tab::fixed) {
            return;
        }
        let tab = pane.remove(pane.active);
        self.panes[1 - from].push(tab);
        self.focus = 1 - from;
        if from == TOP {
            self.panes[TOP].active = 0;
        }
        self.tidy();
    }

    pub fn terms(&self) -> impl Iterator<Item = &Term> {
        let tabs = self.panes.iter().flat_map(|p| &p.tabs);
        tabs.filter_map(|tab| match tab {
            Tab::Term(term) => Some(&**term),
            _ => None,
        })
    }

    pub fn terms_mut(&mut self) -> impl Iterator<Item = &mut Term> {
        let tabs = self.panes.iter_mut().flat_map(|p| &mut p.tabs);
        tabs.filter_map(|tab| match tab {
            Tab::Term(term) => Some(&mut **term),
            _ => None,
        })
    }

    pub fn term_mut(&mut self, id: u64) -> Option<&mut Tab> {
        let mut tabs = self.panes.iter_mut().flat_map(|p| &mut p.tabs);
        tabs.find(|t| matches!(t, Tab::Term(term) if term.id == id))
    }

    /// `false` if it is not here.
    pub fn show_term(&mut self, id: u64) -> bool {
        for (p, pane) in self.panes.iter_mut().enumerate() {
            let here = |t: &Tab| matches!(t, Tab::Term(term) if term.id == id);
            if let Some(i) = pane.tabs.iter().position(here) {
                (pane.active, self.focus) = (i, p);
                return true;
            }
        }
        false
    }

    /// The smallest number not in use.
    pub fn term_name(&self) -> String {
        let names = (1..).map(|n| say!("TERM {}", n));
        let mut free = names.filter(|name| self.terms().all(|t| t.name != *name));
        free.next().unwrap_or_default()
    }

    /// Names for files that are not saved yet.
    pub fn untitled_name(&self) -> String {
        let names = (1..).map(|n| format!("untitled-{n}"));
        let used = |name: &String| self.files().any(|(_, _, f)| f.viewer.path == *name);
        let mut free = names.filter(|name| !used(name));
        free.next().unwrap_or_default()
    }

    pub fn close_terms(&mut self, which: impl Fn(&Term) -> bool) {
        for pane in &mut self.panes {
            let hit = |t: &Tab| matches!(t, Tab::Term(term) if which(term));
            while let Some(i) = pane.tabs.iter().position(hit) {
                pane.remove(i);
            }
        }
        self.tidy();
    }

    pub fn files(&self) -> impl Iterator<Item = (usize, usize, &FileTab)> {
        let panes = self.panes.iter().enumerate();
        panes.flat_map(|(p, pane)| {
            let tabs = pane.tabs.iter().enumerate();
            tabs.filter_map(move |(i, tab)| match tab {
                Tab::File(file) => Some((p, i, &**file)),
                _ => None,
            })
        })
    }

    /// Row and tab number of a file that is already open.
    pub fn find(&self, place: &Place, path: &str) -> Option<(usize, usize)> {
        let same = |f: &FileTab| {
            let v = &f.viewer;
            !v.doc.untitled && v.place == *place && v.path == path
        };
        let found = self.files().find(|(_, _, f)| same(f));
        found.map(|(p, i, _)| (p, i))
    }

    pub fn find_key(&self, key: u64) -> Option<(usize, usize)> {
        let found = self.files().find(|(_, _, f)| f.key == key);
        found.map(|(p, i, _)| (p, i))
    }

    /// The visible file from this folder.
    pub fn shown(&self, place: &Place) -> Option<String> {
        let visible = |(p, i, f): &(usize, usize, &FileTab)| {
            let v = &f.viewer;
            self.panes[*p].active == *i && !v.doc.untitled && v.place == *place
        };
        self.files()
            .filter(visible)
            .last()
            .map(|(_, _, f)| f.viewer.path.clone())
    }

    pub fn find_history(&self, dir: &Path) -> Option<(usize, usize)> {
        let here = |t: &Tab| matches!(t, Tab::History(h) if h.dir == dir);
        let mut panes = self.panes.iter().enumerate();
        panes.find_map(|(p, pane)| Some((p, pane.tabs.iter().position(here)?)))
    }

    /// The tab that is showing a commit. Reused for the next commit.
    pub fn find_commit(&self) -> Option<(usize, usize)> {
        let mut files = self.files();
        let found = files.find(|(_, _, f)| f.viewer.mode == Mode::Commit);
        found.map(|(p, i, _)| (p, i))
    }

    pub fn histories(&mut self) -> impl Iterator<Item = &mut HistoryTab> {
        let tabs = self.panes.iter_mut().flat_map(|p| &mut p.tabs);
        tabs.filter_map(|tab| match tab {
            Tab::History(tab) => Some(&mut **tab),
            _ => None,
        })
    }

    pub fn files_mut(&mut self) -> impl Iterator<Item = &mut FileTab> {
        let tabs = self.panes.iter_mut().flat_map(|p| &mut p.tabs);
        tabs.filter_map(|tab| match tab {
            Tab::File(file) => Some(&mut **file),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests;
