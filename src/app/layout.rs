//! Divides the screen by what is open, and the parts that follow from it.

use ratatui::Frame;
use ratatui::layout::Rect;

use super::App;
use crate::columns;
use crate::inbox::list;
use crate::limits;
use crate::view::{self, Areas};

impl App {
    pub(super) fn layout(&mut self, full: Rect) -> Areas {
        let sessions = self.sessions.len();
        let mut panels = self.panels;
        if sessions == 0 {
            // Nothing here yet, so the space goes to the new leader form.
            panels.right = Some(false);
        }
        let mut areas = view::areas(full, panels);
        // From the bottom: limits, then the Inbox above. The rest is for the session list.
        let left = areas.left;
        let height = limits::height(self.limits.names.len(), left.height);
        (areas.left, areas.limits) = cut(left, height);
        let room = columns::room(areas.left, self.rows().len());
        let height = match left.is_empty() {
            true => 0,
            false => list::height(self.waiting().len(), room),
        };
        (areas.left, areas.inbox) = cut(areas.left, height);
        areas
    }

    pub(super) fn draw_sections(&mut self, f: &mut Frame) {
        limits::section(f, self.areas.limits, &self.limits);
        list::section(f, self.areas.inbox, &self.inbox_rows());
    }
}

/// Cut off the bottom part, `height` rows high.
fn cut(area: Rect, height: u16) -> (Rect, Rect) {
    let height = height.min(area.height);
    let top = Rect {
        height: area.height - height,
        ..area
    };
    let bottom = Rect {
        y: top.bottom(),
        height,
        ..area
    };
    (top, bottom)
}
