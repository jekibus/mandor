//! The git tree tab: opening, refreshing, and its input.

use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};

use super::App;
use crate::desk::{BOTTOM, Desk, HistoryTab, Tab};
use crate::files::{History, Mode, history};

const WHEEL: isize = 3;

fn tree_in(desk: &mut Desk, pane: usize) -> Option<&mut History> {
    match desk.panes[pane].current_mut() {
        Some(Tab::History(tab)) => Some(&mut tab.history),
        _ => None,
    }
}

impl App {
    /// One git tree per folder. One that is already open is just shown again.
    pub(super) fn open_history(&mut self, pane: usize) {
        let Some(place) = self.place() else {
            return;
        };
        let Some(desk) = self.desk() else {
            return;
        };
        let mut pane = if desk.split { pane } else { BOTTOM };
        match desk.find_history(&place.dir) {
            Some((p, i)) => {
                pane = p;
                desk.panes[p].active = i;
            }
            None => {
                let tab = HistoryTab::new(place.dir);
                desk.add_to(pane, Tab::History(Box::new(tab)));
            }
        }
        desk.focus = pane;
    }

    pub(super) fn draw_history(
        &mut self,
        f: &mut Frame,
        area: Rect,
        tab: &mut HistoryTab,
        focused: bool,
    ) {
        if tab.timer.start() {
            let (id, dir) = (tab.id, tab.dir.clone());
            let job = move || history::read(&dir);
            self.work(job, move |app, loaded| {
                let mut tabs = app.center.desks.values_mut().flat_map(Desk::histories);
                if let Some(tab) = tabs.find(|t| t.id == id) {
                    tab.timer.finish();
                    tab.history.finish(loaded);
                }
            });
        }
        let note = self.git.busy(&tab.dir);
        let note = note.or(self.git.note(&tab.dir)).unwrap_or_default();
        tab.history.draw(f, area, focused, note);
    }

    /// Menu for the selected commit.
    fn history_menu(&mut self, pane: usize, at: Position) {
        let desk = self.desk();
        let Some(Tab::History(tab)) = desk.and_then(|d| d.panes[pane].current()) else {
            return;
        };
        let Some(id) = tab.history.selected() else {
            return;
        };
        let refs = tab.history.commit(&id).map(|c| c.refs.clone());
        let dir = tab.dir.clone();
        self.commit_menu(dir, &id, &refs.unwrap_or_default(), at);
    }

    pub(super) fn history_key(&mut self, k: &KeyEvent) {
        let Some(desk) = self.desk() else {
            return;
        };
        let pane = desk.focus;
        let active = desk.panes[pane].active;
        let Some(tree) = tree_in(desk, pane) else {
            return;
        };
        let page = tree.page();
        match k.code {
            KeyCode::Up => tree.step(-1),
            KeyCode::Down => tree.step(1),
            KeyCode::PageUp => tree.step(-page),
            KeyCode::PageDown => tree.step(page),
            KeyCode::Home => tree.step(isize::MIN),
            KeyCode::End => tree.step(isize::MAX),
            KeyCode::Enter => {
                if let Some(id) = tree.selected() {
                    self.open_file(id, Mode::Commit);
                }
            }
            KeyCode::Char('m' | 'M') => {
                let at = tree.menu.as_position();
                self.history_menu(pane, at);
            }
            KeyCode::Esc => desk.close(pane, active),
            _ => {}
        }
    }

    pub(super) fn history_mouse(
        &mut self,
        pane: usize,
        kind: MouseEventKind,
        pos: Position,
    ) -> bool {
        let Some(tree) = self.desk().and_then(|d| tree_in(d, pane)) else {
            return false;
        };
        match kind {
            MouseEventKind::ScrollUp => tree.scroll(-WHEEL),
            MouseEventKind::ScrollDown => tree.scroll(WHEEL),
            MouseEventKind::Down(_) if tree.menu.contains(pos) => self.history_menu(pane, pos),
            MouseEventKind::Down(MouseButton::Right) => {
                if tree.click(pos).is_some() {
                    self.history_menu(pane, pos);
                }
            }
            MouseEventKind::Down(_) => {
                if let Some(id) = tree.click(pos) {
                    self.open_file(id, Mode::Commit);
                }
            }
            _ => return false,
        }
        true
    }
}
