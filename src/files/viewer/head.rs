//! File name and buttons above the content.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::widgets::{Block, Borders, Paragraph};

use super::{Button, Mode, Viewer};
use crate::language::t;
use crate::text::short_path;

impl Viewer {
    pub(super) fn draw_head(&mut self, f: &mut Frame, area: Rect, more: bool) {
        // Shortcut letters only work when this panel has the typing focus.
        let label = |key: &str, name: &str| match self.focused && !key.is_empty() {
            true => format!("[{key} {name}]"),
            false => format!("[{name}]"),
        };
        let editing = self.mode == Mode::Full;
        // While editing, letters and arrows are typing.
        let key = |key: &'static str| if editing { "" } else { key };
        let mut all = Vec::new();
        if editing && self.doc.dirty() {
            all.push((Button::Save, label("^S", t("SAVE"))));
        }
        match self.mode {
            Mode::Full if self.doc.untitled => {}
            Mode::Full => all.push((Button::Mode, label("", t("DIFF")))),
            Mode::Diff => all.push((Button::Mode, label("D", t("FULL")))),
            Mode::Commit => {}
        }
        if more {
            all.push((Button::Previous, label("←", t("PREV"))));
            all.push((Button::Next, label("→", t("NEXT"))));
        }
        all.push((Button::Close, label(key("ESC"), t("CLOSE"))));
        let size = |text: &str| text.chars().count() as u16;
        let total: u16 = all.iter().map(|(_, t)| size(t) + 1).sum();
        let mut x = area.right().saturating_sub(total).max(area.x);
        let room = usize::from(x - area.x).saturating_sub(3);
        let name = short_path(self.path.as_ref(), "\0".as_ref(), room.max(1));
        if room > 0 {
            f.render_widget(Paragraph::new(format!(" {name} ")).bold(), area);
            let used = (size(&name) + 2).min(area.width);
            let rest = Rect::new(area.x + used, area.y, area.width - used, 1);
            f.render_widget(Block::new().borders(Borders::TOP), rest);
            if self.doc.conflict() {
                let room = Rect::new(rest.x, rest.y, x.saturating_sub(rest.x), 1);
                let note = Paragraph::new(t("changed on disk ")).light_yellow();
                f.render_widget(note, room.intersection(rest));
            }
        }
        for (button, text) in all {
            let place = Rect::new(x, area.y, size(&text), 1).intersection(area);
            x += size(&text) + 1;
            f.render_widget(Paragraph::new(text), place);
            self.buttons.push((button, place));
        }
    }
}
