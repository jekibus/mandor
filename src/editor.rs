//! A simple text editor. It knows nothing about files: that is the job of `files::doc`.

pub mod ask;
pub mod clipboard;
mod draw;
mod keys;
mod layout;
mod text;
mod undo;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use ratatui::layout::Rect;
use ratatui::style::Style;

pub use self::keys::Outcome;
pub use self::text::{Pos, Text};
use self::undo::Undo;

/// Colours of one line: the styles and their length in bytes.
pub type Paint = Vec<(Style, usize)>;

/// Start of each screen line, for one version of the content and one width.
type Folds = ((u64, usize), HashMap<usize, Rc<[usize]>>);

pub struct Editor {
    pub text: Text,
    pub cursor: Pos,
    /// The other end of the selection.
    anchor: Option<Pos>,
    /// The column to aim for when moving up and down across short lines.
    goal: Option<usize>,
    undo: Undo,
    /// Increases whenever the content changes.
    pub version: u64,
    paint: Vec<Paint>,
    /// The content must not be changed.
    pub locked: bool,
    /// Without line numbers, for short fields.
    pub plain: bool,
    /// The user tried to change locked content.
    pub refused: bool,
    /// Top screen line: the text line, and which part of it if wrapped.
    top: (usize, usize),
    /// The cursor must be visible at the next draw.
    follow: bool,
    /// Marked and shown, for example a search result.
    pub mark: Option<usize>,
    cache: RefCell<Folds>,
    /// Text width and its position on screen.
    width: usize,
    body: Rect,
    /// The last click and the count, for double and triple clicks.
    clicked: Option<(Instant, Pos, u8)>,
}

impl Default for Editor {
    fn default() -> Self {
        Self::new("")
    }
}

impl Editor {
    pub fn new(text: &str) -> Self {
        Self {
            text: Text::new(text),
            cursor: Pos::default(),
            anchor: None,
            goal: None,
            undo: Undo::default(),
            version: 0,
            paint: Vec::new(),
            locked: false,
            plain: false,
            refused: false,
            top: (0, 0),
            follow: false,
            mark: None,
            cache: RefCell::default(),
            width: 80,
            body: Rect::ZERO,
            clicked: None,
        }
    }

    /// Replace all content, but stay at the place being viewed.
    pub fn reload(&mut self, text: &str) {
        let old = std::mem::replace(self, Self::new(text));
        self.version = old.version + 1;
        self.cursor = self.text.clamp(old.cursor);
        (self.top, self.mark, self.follow) = (old.top, old.mark, old.follow);
        (self.width, self.body) = (old.width, old.body);
        self.plain = old.plain;
        self.top.0 = self.top.0.min(self.text.lines.len() - 1);
    }

    pub fn state(&self) -> u64 {
        self.undo.state()
    }

    pub fn seal(&mut self) {
        self.undo.seal();
    }

    /// Colours from another thread. Ignored if the content has changed again.
    pub fn painted(&mut self, version: u64, paint: Vec<Paint>) {
        if version == self.version {
            self.paint = paint;
        }
    }

    pub fn selection(&self) -> Option<(Pos, Pos)> {
        let anchor = self.anchor.filter(|a| *a != self.cursor)?;
        Some((anchor.min(self.cursor), anchor.max(self.cursor)))
    }

    /// The only way to change the content, so that everything can be undone.
    fn edit(&mut self, from: Pos, to: Pos, new: &str) {
        if from == to && new.is_empty() {
            return;
        }
        if self.locked {
            self.refused = true;
            return;
        }
        let old = self.text.slice(from, to);
        self.repaint(from, to, new);
        self.text.replace(from, to, new);
        self.undo.add(from, old, new.into(), self.cursor);
        self.place(text::after(from, new));
    }

    /// The cursor moved because the content changed.
    fn place(&mut self, pos: Pos) {
        self.version += 1;
        self.cursor = pos;
        (self.anchor, self.goal, self.follow) = (None, None, true);
    }

    pub fn insert(&mut self, new: &str) {
        let (from, to) = self.selection().unwrap_or((self.cursor, self.cursor));
        self.edit(from, to, new);
    }

    /// Terminals send a newline in pasted text as `\r`.
    pub fn paste(&mut self, new: &str) {
        self.undo.seal();
        self.insert(&new.replace("\r\n", "\n").replace('\r', "\n"));
        self.undo.seal();
    }

    /// Delete the selection, or from the cursor up to `to`.
    fn erase(&mut self, to: Pos) {
        let range = (self.cursor.min(to), self.cursor.max(to));
        let (from, to) = self.selection().unwrap_or(range);
        self.edit(from, to, "");
    }

    fn undo(&mut self) {
        if let Some(pos) = self.undo.undo(&mut self.text) {
            self.paint.clear();
            self.place(pos);
        }
    }

    fn redo(&mut self) {
        if let Some(pos) = self.undo.redo(&mut self.text) {
            self.paint.clear();
            self.place(pos);
        }
    }

    fn go(&mut self, to: Pos, select: bool) {
        self.anchor = match select {
            true => self.anchor.or(Some(self.cursor)),
            false => None,
        };
        self.cursor = to;
        (self.goal, self.follow) = (None, true);
        self.undo.seal();
    }

    /// The first letter on the line, then the leftmost column if already there.
    fn line_start(&self) -> Pos {
        let first = self.text.indent(self.cursor.line).len();
        let at = if self.cursor.at == first { 0 } else { first };
        Pos { at, ..self.cursor }
    }

    fn line_end(&self) -> Pos {
        let at = self.text.lines[self.cursor.line].len();
        Pos { at, ..self.cursor }
    }

    /// Lines touched by the selection. A line with nothing selected in it is left out.
    fn touched(&self) -> (usize, usize) {
        let (from, to) = self.selection().unwrap_or((self.cursor, self.cursor));
        let last = to.line - usize::from(to.at == 0 && to.line > from.line);
        (from.line, last)
    }

    /// Change the start of each selected line, keeping the selection.
    fn shift(&mut self, change: impl Fn(&Text, usize) -> (usize, String)) {
        let (mut cursor, mut anchor) = (self.cursor, self.anchor);
        let (first, last) = self.touched();
        self.undo.seal();
        for line in first..=last {
            let (cut, add) = change(&self.text, line);
            let start = Pos { line, at: 0 };
            self.edit(start, Pos { line, at: cut }, &add);
            let ends = [Some(&mut cursor), anchor.as_mut()];
            for pos in ends.into_iter().flatten() {
                if pos.line == line && pos.at > 0 {
                    pos.at = pos.at.saturating_sub(cut) + add.len();
                }
            }
        }
        self.undo.seal();
        if !self.locked {
            (self.cursor, self.anchor) = (cursor, anchor);
        }
    }

    fn indent(&mut self) {
        let step = self.text.step();
        self.shift(|text, line| match text.lines[line].is_empty() {
            true => (0, String::new()),
            false => (0, step.clone()),
        });
    }

    fn outdent(&mut self) {
        let size = self.text.step().len();
        self.shift(|text, line| match text.indent(line) {
            i if i.starts_with('\t') => (1, String::new()),
            i => (i.len().min(size), String::new()),
        });
    }

    /// Swap the selected lines with the line above or below.
    fn move_lines(&mut self, down: bool) {
        let (first, last) = self.touched();
        if (!down && first == 0) || (down && last + 1 == self.text.lines.len()) || self.locked {
            return;
        }
        let (from, to) = if down {
            (first, last + 1)
        } else {
            (first - 1, last)
        };
        let mut lines = self.text.lines[from..=to].to_vec();
        match down {
            true => lines.rotate_right(1),
            false => lines.rotate_left(1),
        }
        let (mut cursor, mut anchor) = (self.cursor, self.anchor);
        self.undo.seal();
        let end = Pos {
            line: to,
            at: self.text.lines[to].len(),
        };
        self.edit(Pos { line: from, at: 0 }, end, &lines.join("\n"));
        self.undo.seal();
        for pos in [Some(&mut cursor), anchor.as_mut()].into_iter().flatten() {
            pos.line = if down { pos.line + 1 } else { pos.line - 1 };
        }
        cursor = self.text.clamp(cursor);
        (self.cursor, self.anchor) = (cursor, anchor.map(|a| self.text.clamp(a)));
    }
}

#[cfg(test)]
mod tests;
