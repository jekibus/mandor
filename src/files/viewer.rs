//! Content of a file, diff, or commit in the center, below the terminal.

mod head;

use crate::language::{self, t};
use anyhow::Result;
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

use super::code::{self, Row};
use super::save::hash;
use super::{Doc, Place, commit, diff, read_bytes};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    /// File content, which can be edited.
    Full,
    Diff,
    /// `path` holds the commit ID.
    Commit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    Save,
    Mode,
    Previous,
    Next,
    Close,
}

pub struct Viewer {
    pub place: Place,
    pub path: String,
    pub mode: Mode,
    /// Keys go here, not to Claude.
    pub focused: bool,
    pub first: usize,
    pub doc: Doc,
    rows: Option<Vec<Row>>,
    error: Option<String>,
    /// Marker of the last content, so that unchanged content is not coloured again.
    seen: u64,
    /// Lines that fit on screen.
    room: usize,
    buttons: Vec<(Button, Rect)>,
}

/// Result of reading a file. `None` if the content is still the same.
pub type Loaded = Result<Option<(u64, Content)>>;

pub enum Content {
    Rows(Vec<Row>),
    Bytes(Vec<u8>),
}

impl Viewer {
    pub fn new(place: Place, path: String, mode: Mode) -> Self {
        Self {
            place,
            path,
            mode,
            focused: false,
            first: 0,
            doc: Doc::default(),
            rows: None,
            error: None,
            seen: 0,
            room: 0,
            buttons: Vec::new(),
        }
    }

    /// Work for another thread.
    pub fn loader(&self) -> impl FnOnce() -> Loaded + Send + 'static {
        let (place, path, mode) = (self.place.clone(), self.path.clone(), self.mode);
        let known = match mode {
            Mode::Full => self.doc.known(),
            _ => self.rows.as_ref().map(|_| self.seen),
        };
        move || {
            let bytes = match mode {
                Mode::Full => read_bytes(&place.dir, &path)?,
                Mode::Diff => diff(&place, &path)?.into_bytes(),
                Mode::Commit => commit(&place.dir, &path)?.into_bytes(),
            };
            let hash = hash(&bytes);
            if known == Some(hash) {
                return Ok(None);
            }
            let text = || String::from_utf8_lossy(&bytes);
            let content = match mode {
                Mode::Diff => Content::Rows(code::diff(&text())),
                Mode::Commit => Content::Rows(code::commit(&text())),
                Mode::Full => Content::Bytes(bytes),
            };
            Ok(Some((hash, content)))
        }
    }

    pub fn finish(&mut self, loaded: Loaded) {
        self.error = loaded.as_ref().err().map(language::error);
        match loaded {
            Ok(Some((hash, Content::Bytes(bytes)))) => self.doc.read(hash, &bytes),
            Ok(Some((seen, Content::Rows(rows)))) => (self.seen, self.rows) = (seen, Some(rows)),
            Ok(None) => {}
            Err(_) if self.mode == Mode::Full => self.doc.missing(),
            Err(_) => self.rows = None,
        }
    }

    pub fn toggle(&mut self) {
        self.mode = match self.mode {
            Mode::Full => Mode::Diff,
            Mode::Diff => Mode::Full,
            Mode::Commit => return,
        };
        (self.first, self.rows, self.error) = (0, None, None);
    }

    /// The lower limit is enforced when drawing.
    pub fn scroll(&mut self, lines: isize) {
        self.first = self.first.saturating_add_signed(lines);
    }

    pub fn page(&self) -> isize {
        self.room.saturating_sub(1).max(1) as isize
    }

    pub fn button(&self, pos: Position) -> Option<Button> {
        let hit = self.buttons.iter().find(|(_, r)| r.contains(pos));
        hit.map(|(b, _)| *b)
    }

    /// `more`: there are other changed files to open next. `typing`: the cursor is shown.
    pub fn draw(&mut self, f: &mut Frame, area: Rect, more: bool, typing: bool) {
        self.buttons.clear();
        if area.is_empty() {
            return;
        }
        let color = if self.focused {
            Color::LightCyan
        } else {
            Color::Reset
        };
        let block = Block::new().borders(Borders::TOP).border_style(color);
        let body = block.inner(area);
        f.render_widget(block, area);
        self.draw_head(f, Rect { height: 1, ..area }, more);
        self.room = usize::from(body.height);
        if self.mode == Mode::Full && self.doc.loaded() {
            self.doc.settle();
            return self.doc.editor.draw(f, body, typing);
        }
        let note = match (&self.rows, &self.error) {
            (_, Some(error)) => Some((error.as_str(), Style::new().fg(Color::LightRed))),
            (None, _) => Some((t("loading..."), Style::new().dim())),
            (Some(rows), _) if rows.is_empty() => {
                Some((t("No changes in this file."), Style::new().dim()))
            }
            _ => None,
        };
        if let Some((text, style)) = note {
            let text = Paragraph::new(format!(" {text}")).style(style);
            return f.render_widget(text.wrap(Wrap { trim: true }), body);
        }
        let rows = self.rows.as_deref().unwrap_or_default();
        let last = rows.iter().filter_map(|r| r.number).max().unwrap_or(0);
        let gutter = last.to_string().len();
        let width = usize::from(body.width).saturating_sub(gutter + 2);
        // A wrapped line takes more than one screen line.
        let mut left = self.room;
        let fits = |row: &&Row| {
            let size = wrap(&row.text, width).len();
            let fits = size <= left;
            left = left.saturating_sub(size);
            fits
        };
        let tail = rows.iter().rev().take_while(fits).count().max(1);
        self.first = self.first.min(rows.len() - tail);
        let mut lines = Vec::new();
        for row in &rows[self.first..] {
            if lines.len() >= self.room {
                break;
            }
            let number = row.number.map_or(String::new(), |n| n.to_string());
            for (i, part) in wrap(&row.text, width).into_iter().enumerate() {
                let number = if i == 0 { number.as_str() } else { "" };
                let number = Span::raw(format!("{number:>gutter$}  "));
                let mut line = vec![number.dim()];
                line.extend(part);
                lines.push(Line::from(line));
            }
        }
        f.render_widget(Paragraph::new(lines), body);
    }
}

/// Long lines continue below, so that nothing is hidden.
fn wrap(spans: &[Span<'static>], width: usize) -> Vec<Vec<Span<'static>>> {
    let mut lines = vec![Vec::new()];
    let mut used = 0;
    for span in spans {
        let mut part = String::new();
        for c in span.content.chars() {
            let size = match c.is_ascii() {
                true => 1,
                false => Span::raw(c.to_string()).width(),
            };
            if used + size > width.max(2) {
                let done = Span::styled(std::mem::take(&mut part), span.style);
                lines.last_mut().unwrap().push(done);
                lines.push(Vec::new());
                used = 0;
            }
            part.push(c);
            used += size;
        }
        let last = lines.last_mut().unwrap();
        last.push(Span::styled(part, span.style));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_continue_below() {
        let lines = wrap(&[Span::raw("abc"), Span::raw("de日本")], 4);
        let text = |l: &Vec<Span>| l.iter().map(|s| s.content.to_string()).collect::<String>();
        let lines: Vec<_> = lines.iter().map(text).collect();
        assert_eq!(lines, ["abcd", "e日", "本"]);
        assert_eq!(wrap(&[], 4).len(), 1);
    }
}
