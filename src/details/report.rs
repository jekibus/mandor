//! The whole last report of a session in a dialog.

use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::Stylize;
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::language::{say, t};
use crate::text::wrap;

const CLOSE: &str = "[ESC CLOSE]";
const WHEEL: usize = 3;

/// Leave out the marks of Markdown, which are only noise in a narrow column.
pub fn tidy(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in text.trim().lines() {
        let title = line.trim_start_matches('#');
        let line = match line.starts_with('#') && title.starts_with(' ') {
            true => title.trim_start(),
            false => line,
        };
        let line = line.trim_end().replace("**", "").replace('`', "");
        let blank = |l: &String| l.trim().is_empty();
        if !(blank(&line) && lines.last().is_some_and(blank)) {
            lines.push(line);
        }
    }
    lines.join("\n")
}

pub struct Report {
    title: String,
    text: String,
    first: usize,
    room: usize,
    close: Rect,
}

impl Report {
    pub fn new(name: &str, text: &str) -> Self {
        Self {
            title: say!(" Last report: {} ", name),
            text: tidy(text),
            first: 0,
            room: 0,
            close: Rect::ZERO,
        }
    }

    pub fn draw(&mut self, f: &mut Frame) {
        let full = f.area();
        let width = full.width.min(110);
        let lines = wrap(&self.text, usize::from(width.saturating_sub(4)));
        // The borders, an empty line, and the button.
        let height = (lines.len() as u16).saturating_add(4);
        let height = height.min(full.height * 9 / 10);
        let area = full.centered(Constraint::Length(width), Constraint::Length(height));
        f.render_widget(Clear, area);
        let block = Block::bordered().title(self.title.as_str());
        let inner = block.inner(area);
        f.render_widget(block, area);
        self.room = usize::from(inner.height.saturating_sub(2));
        let end = lines.len().saturating_sub(self.room);
        self.first = self.first.min(end);
        let row = |y: u16| {
            let width = inner.width.saturating_sub(2);
            Rect::new(inner.x + 1, y, width, 1).intersection(inner)
        };
        let shown = lines.into_iter().skip(self.first).take(self.room);
        for (line, y) in shown.zip(inner.y..) {
            f.render_widget(Paragraph::new(line), row(y));
        }
        let bottom = row(inner.bottom().saturating_sub(1));
        let size = t(CLOSE).len() as u16;
        self.close = Rect::new(bottom.x, bottom.y, size, 1).intersection(bottom);
        f.render_widget(Paragraph::new(t(CLOSE)), self.close);
        if end > 0 {
            let note = Rect::new(bottom.x + size + 2, bottom.y, bottom.width, 1);
            let text = Paragraph::new(t("scroll to read everything")).dim();
            f.render_widget(text, note.intersection(bottom));
        }
    }

    /// `true` if the dialog closes. The lower limit is enforced when drawing.
    pub fn on_key(&mut self, k: &KeyEvent) -> bool {
        match k.code {
            KeyCode::Esc | KeyCode::Enter => return true,
            KeyCode::Up => self.first = self.first.saturating_sub(1),
            KeyCode::Down => self.first += 1,
            KeyCode::PageUp => self.first = self.first.saturating_sub(self.room),
            KeyCode::PageDown => self.first += self.room,
            _ => {}
        }
        false
    }

    pub fn on_mouse(&mut self, m: &MouseEvent) -> bool {
        match m.kind {
            MouseEventKind::ScrollUp => self.first = self.first.saturating_sub(WHEEL),
            MouseEventKind::ScrollDown => self.first += WHEEL,
            MouseEventKind::Down(_) => {
                return self.close.contains(Position::new(m.column, m.row));
            }
            _ => {}
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_out_markdown_marks() {
        let text = "## Done\n\n\n**Fixed** `a.rs`.\n- one\n  - two\n#12 is next\n";
        let want = "Done\n\nFixed a.rs.\n- one\n  - two\n#12 is next";
        assert_eq!(tidy(text), want);
    }
}
