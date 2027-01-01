//! Center column: the tabs of the selected session, in one or two rows.

mod input;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::widgets::Paragraph;

use super::{App, size_of};
use crate::desk::{BOTTOM, Desk, FileTab, TOP, Tab};
use crate::language::t;
use crate::session::Session;
use crate::tabs::{self, Button};
use crate::view::{self, Buttons};

/// Tabs of a session that is gone for a moment, for example while switching accounts, are kept.
const KEEP: Duration = Duration::from_secs(5);
/// Minimum height of one row: the tabs and their content.
const LEAST: u16 = 3;
pub(super) const SHELL: &str = "shell ";

pub struct Center {
    pub(super) desks: HashMap<String, Desk>,
    /// Share of the full height taken by the top row.
    pub(super) share: f32,
    hits: [tabs::Hits; 2],
    /// The row that shows the choices after `[+]` is clicked.
    adding: Option<usize>,
    /// The divider is being dragged.
    resizing: bool,
    /// The click started in this row, so its drag and release belong to it too.
    pub held: Option<usize>,
}

impl Default for Center {
    fn default() -> Self {
        Self {
            desks: HashMap::new(),
            share: 0.5,
            hits: Default::default(),
            adding: None,
            resizing: false,
            held: None,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Part {
    row: Rect,
    pub(super) body: Rect,
}

/// Where the tabs and content of each row go. A screen that is too short only fits the content.
pub(super) fn parts(area: Rect, split: bool, share: f32) -> [Part; 2] {
    if area.height < LEAST * 2 {
        let only = Part {
            row: Rect::ZERO,
            body: area,
        };
        return [only, Part::default()];
    }
    let part = |y: u16, height: u16| Part {
        row: Rect {
            y,
            height: 1,
            ..area
        },
        body: Rect {
            y: y + 1,
            height: height - 1,
            ..area
        },
    };
    if !split {
        return [part(area.y, area.height), Part::default()];
    }
    let top = (f32::from(area.height) * share).round() as u16;
    let top = top.clamp(LEAST, area.height - LEAST);
    [part(area.y, top), part(area.y + top, area.height - top)]
}

/// A name that stays the same after the session is reopened.
pub(super) fn key(s: &Session) -> String {
    match (&s.worker, &s.leader) {
        (Some(id), _) => format!("worker {id}"),
        (_, Some(name)) => format!("leader {name}"),
        _ => format!("{SHELL}{:?}", s.pid),
    }
}

impl App {
    /// Tabs of the selected session.
    pub(super) fn desk(&mut self) -> Option<&mut Desk> {
        let key = key(self.sessions.get(self.active)?);
        self.center.desks.get_mut(&key)
    }

    /// File tabs in all sessions.
    pub(super) fn all_files(&mut self) -> impl Iterator<Item = &mut FileTab> {
        self.center.desks.values_mut().flat_map(Desk::files_mut)
    }

    fn parts(&mut self) -> [Part; 2] {
        let (area, share) = (self.areas.center, self.center.share);
        let split = self.desk().is_some_and(|d| d.split);
        parts(area, split, share)
    }

    /// Prepare the tabs of each session, and fit Claude's screen to its place.
    pub(super) fn arrange(&mut self) {
        let keys: Vec<_> = self.sessions.iter().map(key).collect();
        for key in &keys {
            if !self.center.desks.contains_key(key) {
                let desk = self.restored(key);
                self.center.desks.insert(key.clone(), desk);
            }
            if let Some(desk) = self.center.desks.get_mut(key) {
                desk.gone = None;
            }
        }
        self.center.desks.retain(|key, desk| {
            let gone = !keys.contains(key);
            // Its terminals keep running until the session is reopened. A nameless session cannot come back.
            let working = desk.terms().any(|t| t.session.alive()) && !key.starts_with(SHELL);
            !gone || working || desk.gone.get_or_insert_with(Instant::now).elapsed() < KEEP
        });
        self.areas.terminal = self.parts()[TOP].body;
        let (area, share) = (self.areas.center, self.center.share);
        for desk in self.center.desks.values_mut() {
            // The output of a command stays readable.
            desk.close_terms(|t| t.run.is_none() && !t.session.alive());
            let parts = parts(area, desk.split, share);
            for (pane, part) in desk.panes.iter_mut().zip(parts) {
                for tab in &mut pane.tabs {
                    if let Tab::Term(term) = tab {
                        term.session.resize(size_of(part.body));
                        term.session.flush_stale_sync();
                    }
                }
            }
        }
        for (s, key) in self.sessions.iter_mut().zip(keys) {
            let split = self.center.desks[&key].split;
            let mut body = parts(area, split, share)[TOP].body;
            if !s.alive() {
                // Leave room for the choice box below it.
                body.height = body.height.saturating_sub(view::ENDED);
            }
            s.resize(size_of(body));
            s.flush_stale_sync();
        }
    }

    /// Move to another session. Typing goes to the top row.
    pub(super) fn select(&mut self, i: usize) {
        self.active = i;
        self.popups.clear();
        self.center.adding = None;
        if let Some(desk) = self.desk() {
            desk.focus = TOP;
        }
    }

    pub(super) fn draw_center(&mut self, f: &mut Frame) {
        self.ended = Buttons::default();
        self.center.hits = Default::default();
        let Some(s) = self.sessions.get(self.active) else {
            return;
        };
        let worker = s.worker.is_some();
        let plan = s.alive() && s.screen().has_plan();
        let (key, parts) = (key(s), self.parts());
        // Taken out for a moment, because drawing its content needs other parts.
        let Some(mut desk) = self.center.desks.remove(&key) else {
            return;
        };
        let typing = self.popups.is_empty();
        for (p, part) in parts.iter().enumerate() {
            if part.body.is_empty() {
                continue;
            }
            let focused = desk.focus == p;
            let pane = &mut desk.panes[p];
            let tabs: Vec<_> = pane
                .tabs
                .iter()
                .map(|t| (t.title(worker), !t.fixed()))
                .collect();
            let movable = pane.current().is_some_and(|t| !t.fixed());
            let mut buttons = match (p, desk.split) {
                (TOP, false) => vec![Button::Split],
                (TOP, true) if movable => vec![Button::Down],
                (TOP, true) => Vec::new(),
                _ if movable => vec![Button::Up, Button::Unsplit],
                _ => vec![Button::Unsplit],
            };
            if p == TOP && plan {
                buttons.insert(0, Button::Plan);
            }
            let row = tabs::Row {
                tabs: &tabs,
                active: pane.active,
                focused,
                buttons: &buttons,
                line: p == BOTTOM,
                adding: self.center.adding == Some(p),
            };
            self.center.hits[p] = tabs::draw(f, part.row, &row);
            match pane.current_mut() {
                Some(Tab::Claude) => self.draw_claude(f, part.body, focused && typing),
                Some(Tab::File(file)) => {
                    self.draw_file(f, part.body, file, (focused, focused && typing));
                }
                Some(Tab::History(tab)) => self.draw_history(f, part.body, tab, focused),
                Some(Tab::Term(term)) => {
                    let screen = term.session.screen();
                    view::terminal(f, part.body, &screen.term, focused && typing);
                }
                None => {
                    let text = t(" Open a file from the right, or a terminal with [+].");
                    f.render_widget(Paragraph::new(text).dim(), part.body);
                }
            }
        }
        self.center.desks.insert(key, desk);
    }

    fn draw_claude(&mut self, f: &mut Frame, full: Rect, focused: bool) {
        let session = &self.sessions[self.active];
        let alive = session.alive();
        let mut area = full;
        if !alive {
            area.height = full.height.saturating_sub(view::ENDED);
        }
        view::terminal(f, area, &session.screen().term, focused && alive);
        if !alive {
            let below = Rect::new(full.x, area.bottom(), full.width, view::ENDED);
            let again = session.leader.is_some() || session.worker.is_some();
            self.ended = view::ended(f, below.intersection(full), &session.name, again);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn divides_the_column() {
        let area = Rect::new(5, 1, 40, 20);
        let sizes = |height, split, share| {
            let parts = parts(Rect { height, ..area }, split, share);
            parts.map(|p| (p.row.y, p.body.y, p.body.height))
        };
        assert_eq!(sizes(20, false, 0.5), [(1, 2, 19), (0, 0, 0)]);
        assert_eq!(sizes(20, true, 0.5), [(1, 2, 9), (11, 12, 9)]);
        assert_eq!(sizes(20, true, 0.1), [(1, 2, 2), (4, 5, 16)]);
        assert_eq!(sizes(4, true, 0.5), [(0, 1, 4), (0, 0, 0)]);
    }
}
