//! Click, drag, and scroll.

use crossterm::event::{MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use super::App;
use super::popup::{bar_works, covers};
use crate::bar;
use crate::columns::{self, Click, Target};

impl App {
    pub(super) fn on_mouse(&mut self, m: MouseEvent) -> bool {
        let pos = Position::new(m.column, m.row);
        let down = matches!(m.kind, MouseEventKind::Down(_));
        let moved = matches!(m.kind, MouseEventKind::Moved);
        let button = bar::at(self.areas.bar, pos).filter(|_| down);
        if let Some(action) = button.filter(|a| bar_works(self.popups.last(), *a)) {
            self.run(action);
            return true;
        }
        if down && self.popups.is_empty() && self.summary_click(pos) {
            return true;
        }
        if self.popup_mouse(&m) {
            return !moved;
        }
        if down && self.areas.limits.contains(pos) && !covers(self.popups.last()).contains(pos) {
            self.open_limits();
            return true;
        }
        if down && self.areas.inbox.contains(pos) && !covers(self.popups.last()).contains(pos) {
            self.inbox_click(pos);
            return true;
        }
        let free = !covers(self.popups.last()).contains(pos);
        if self.areas.left.contains(pos) && free && !self.holding(m.kind) {
            return self.left_mouse(m.kind, pos);
        }
        if !self.popups.is_empty() {
            return false;
        }
        if self.areas.right.contains(pos) && !self.holding(m.kind) {
            let hit = self.files_mouse(m.kind, pos);
            let hit = hit.or_else(|| self.details_mouse(m.kind, pos));
            return hit.unwrap_or_else(|| self.right_mouse(m.kind, pos));
        }
        self.center_mouse(m)
    }

    fn left_mouse(&mut self, kind: MouseEventKind, pos: Position) -> bool {
        match kind {
            MouseEventKind::ScrollUp => self.old_first = self.old_first.saturating_sub(1),
            // The lower limit is enforced when drawing.
            MouseEventKind::ScrollDown => self.old_first += 1,
            MouseEventKind::Down(_) => {
                let mut old = self.old_leaders();
                let mut rows = self.rows();
                match columns::click(self.areas.left, pos, &rows, old.len(), self.old_first) {
                    Some(Click::Row(row, button)) => match rows.swap_remove(row).target {
                        Target::Session(i) if button => self.ask_close_session(i),
                        Target::Session(i) => {
                            self.select(i);
                        }
                        Target::Stopped(id) if button => self.ask_delete_stopped(&id),
                        Target::Stopped(id) => self.open_stopped(&id),
                        Target::More => {
                            self.popups.clear();
                            self.open_manager();
                        }
                    },
                    Some(Click::Resume(i)) => self.resume(&old[i].name),
                    Some(Click::Delete(i)) => self.ask_delete(old.swap_remove(i).name),
                    None => return false,
                }
            }
            _ => return false,
        }
        true
    }
}
