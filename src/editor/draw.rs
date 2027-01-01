//! Drawing the editor, scrolling, and clicking in it.

use std::time::{Duration, Instant};

use crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_segmentation::UnicodeSegmentation;

use super::layout::{TAB, width};
use super::{Editor, Paint, Pos};

const WHEEL: isize = 3;
const DOUBLE: Duration = Duration::from_millis(400);

/// Cut the colours of one line by byte position.
fn cut(paint: &Paint, from: usize, to: usize) -> Paint {
    let mut at = 0;
    let mut out = Vec::new();
    for (style, len) in paint {
        let (start, end) = (at.max(from), (at + len).min(to));
        if start < end {
            out.push((*style, end - start));
        }
        at += len;
    }
    out
}

impl Editor {
    /// Shift the colours along with typing, while waiting for the right ones from another thread.
    pub(super) fn repaint(&mut self, from: Pos, to: Pos, new: &str) {
        if to.line >= self.paint.len() {
            return self.paint.truncate(from.line);
        }
        let mut head = cut(&self.paint[from.line], 0, from.at);
        let tail = cut(&self.paint[to.line], to.at, usize::MAX);
        let style = head.last().map_or(Style::new(), |(s, _)| *s);
        let mut parts = new.split('\n').map(str::len);
        head.push((style, parts.next().unwrap_or(0)));
        let mut lines = vec![head];
        lines.extend(parts.map(|len| vec![(Style::new(), len)]));
        if let Some(last) = lines.last_mut() {
            last.extend(tail);
        }
        self.paint.splice(from.line..=to.line, lines);
    }

    pub(super) fn page(&self) -> isize {
        self.body.height.saturating_sub(1).max(1) as isize
    }

    /// The lower limit is enforced when drawing.
    fn scroll(&mut self, rows: isize) {
        self.top = self.walk(self.top, rows);
        self.follow = false;
    }

    /// Show this line and mark its number.
    pub fn show_line(&mut self, number: usize) {
        let line = number.saturating_sub(1).min(self.text.lines.len() - 1);
        (self.cursor, self.anchor) = (Pos { line, at: 0 }, None);
        let above = usize::from(self.body.height) / 3;
        self.top = self.walk((line, 0), -(above as isize));
        (self.mark, self.follow) = (Some(line), true);
    }

    pub fn on_mouse(&mut self, m: &MouseEvent) {
        let (x, y) = (m.column, m.row);
        let hit = |s: &Self| {
            let left = s.body.right().saturating_sub(s.width as u16 + 1);
            let row = y.clamp(s.body.y, s.body.bottom().saturating_sub(1)) - s.body.y;
            let spot = s.walk(s.top, row as isize);
            // Below the last line: end of the text.
            match s.walk(s.top, row as isize - 1) == spot && row > 0 {
                true => s.text.end(),
                false => s.at_spot(spot, usize::from(x.saturating_sub(left))),
            }
        };
        match m.kind {
            MouseEventKind::ScrollUp => self.scroll(-WHEEL),
            MouseEventKind::ScrollDown => self.scroll(WHEEL),
            MouseEventKind::Down(_) => {
                let pos = hit(self);
                let again = self
                    .clicked
                    .filter(|c| c.0.elapsed() < DOUBLE && c.1 == pos);
                let count = again.map_or(1, |c| c.2 % 3 + 1);
                self.clicked = Some((Instant::now(), pos, count));
                self.go(pos, m.modifiers.contains(KeyModifiers::SHIFT));
                if count > 1 {
                    let line = |at| Pos { at, ..pos };
                    let (from, to) = match count {
                        2 => self.text.word_at(pos),
                        _ => (line(0), line(self.text.lines[pos.line].len())),
                    };
                    (self.anchor, self.cursor) = (Some(from), to);
                }
                self.follow = false;
            }
            MouseEventKind::Drag(_) => {
                if y < self.body.y {
                    self.scroll(-1);
                } else if y >= self.body.bottom() {
                    self.scroll(1);
                }
                let pos = hit(self);
                self.go(pos, true);
            }
            _ => {}
        }
    }

    /// `typing`: the cursor is shown.
    pub fn draw(&mut self, f: &mut Frame, body: Rect, typing: bool) {
        let count = self.text.lines.len();
        let digits = count.to_string().len();
        let gutter = if self.plain { 0 } else { digits + 2 };
        // A cursor that was visible stays visible after the size changes.
        if self.body.as_size() != body.as_size() {
            let last = self.walk(self.top, self.body.height as isize - 1);
            let at = self.spot(self.cursor).0;
            self.follow |= self.body.is_empty() || (self.top <= at && at <= last);
        }
        self.body = body;
        // One column is kept for the cursor at the end of a full line.
        self.width = usize::from(body.width).saturating_sub(gutter + 1).max(2);
        let room = isize::from(body.height as i16);
        if room == 0 {
            return;
        }
        self.top = self.walk((self.top.0.min(count - 1), self.top.1), 0);
        self.top.1 = self.top.1.min(self.folds(self.top.0).len() - 1);
        let (at, col) = self.spot(self.cursor);
        if std::mem::take(&mut self.follow) {
            self.top = self.top.min(at).max(self.walk(at, 1 - room));
        }
        let end = (count - 1, self.folds(count - 1).len() - 1);
        self.top = self.top.min(self.walk(end, 1 - room));

        let mut lines = Vec::new();
        let mut row = self.top;
        for y in 0..body.height {
            let folds = self.folds(row.0);
            let from = folds[row.1];
            let to = folds.get(row.1 + 1).copied();
            let number = match row.1 {
                0 => (row.0 + 1).to_string(),
                _ => String::new(),
            };
            let number = Span::raw(match self.plain {
                true => String::new(),
                false => format!("{number:>digits$}  "),
            });
            let mut line = vec![match (self.mark, typing && at.0 == row.0) {
                (Some(mark), _) if mark == row.0 => number.black().on_light_yellow(),
                (_, true) => number,
                _ => number.dim(),
            }];
            line.extend(self.spans(row.0, from, to));
            lines.push(Line::from(line));
            if typing && row == at {
                let x = body.x + (gutter + col) as u16;
                f.set_cursor_position(Position::new(x.min(body.right() - 1), body.y + y));
            }
            let next = self.walk(row, 1);
            if next == row {
                break;
            }
            row = next;
        }
        f.render_widget(Paragraph::new(lines), body);
    }

    /// Content of one screen line with its colours and selection.
    fn spans(&self, line: usize, from: usize, to: Option<usize>) -> Vec<Span<'static>> {
        let text = &self.text.lines[line];
        let picked = self.selection().map(|(a, b)| {
            let start = if a.line < line { 0 } else { a.at };
            let end = if b.line > line { usize::MAX } else { b.at };
            let inside = a.line <= line && line <= b.line;
            if inside { start..end } else { 0..0 }
        });
        let picked = picked.unwrap_or(0..0);
        let mut paint = self.paint.get(line).into_iter().flatten();
        let mut current = paint.next();
        let mut painted = current.map_or(0, |p| p.1);
        let mut out: Vec<Span> = Vec::new();
        let mut put = |part: &str, style: Style| match out.last_mut() {
            Some(last) if last.style == style => last.content.to_mut().push_str(part),
            _ => out.push(Span::styled(part.to_string(), style)),
        };
        let end = to.unwrap_or(text.len());
        for (i, g) in text[from..end].grapheme_indices(true) {
            let at = from + i;
            while current.is_some() && painted <= at {
                current = paint.next();
                painted += current.map_or(0, |p| p.1);
            }
            let style = current.map_or(Style::new(), |p| p.0);
            let style = if picked.contains(&at) {
                style.reversed()
            } else {
                style
            };
            match g {
                "\t" => put(TAB, style),
                _ if width(g) == 0 => {}
                _ => put(g, style),
            }
        }
        // A newline that is part of the selection.
        if to.is_none() && picked.end == usize::MAX {
            put(" ", Style::new().reversed());
        }
        out
    }
}
