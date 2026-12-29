//! Long text lines become several screen lines, and where the cursor goes in them.

use std::collections::HashMap;
use std::rc::Rc;

use ratatui::text::Span;
use unicode_segmentation::UnicodeSegmentation;

use super::{Editor, Pos};

/// A line this long is usually minified code.
const LONG: usize = 1000;
pub const TAB: &str = "    ";

/// Width on screen. Control characters are not drawn, because they can break the screen.
pub fn width(text: &str) -> usize {
    match text.as_bytes() {
        b"\t" => TAB.len(),
        [b] => usize::from(!b.is_ascii_control()),
        _ if text.chars().any(char::is_control) => 0,
        _ => Span::raw(text).width(),
    }
}

/// Start of each screen line for one text line. Long lines continue below.
fn folds(line: &str, room: usize) -> Vec<usize> {
    let mut starts = vec![0];
    if line.len() <= room && line.is_ascii() && !line.contains('\t') {
        return starts;
    }
    let mut used = 0;
    for (at, g) in line.grapheme_indices(true) {
        let size = width(g);
        if used + size > room && used > 0 {
            starts.push(at);
            used = 0;
        }
        used += size;
    }
    starts
}

impl Editor {
    /// Very long lines are remembered, because their wrapping is computed many times.
    pub(super) fn folds(&self, line: usize) -> Rc<[usize]> {
        let text = &self.text.lines[line];
        if text.len() < LONG {
            return folds(text, self.width).into();
        }
        let mut cache = self.cache.borrow_mut();
        if cache.0 != (self.version, self.width) {
            *cache = ((self.version, self.width), HashMap::new());
        }
        let found = cache.1.entry(line);
        found
            .or_insert_with(|| folds(text, self.width).into())
            .clone()
    }

    /// Screen line and column of a position.
    pub(super) fn spot(&self, pos: Pos) -> ((usize, usize), usize) {
        let folds = self.folds(pos.line);
        let part = folds.iter().rposition(|s| *s <= pos.at).unwrap_or(0);
        let before = &self.text.lines[pos.line][folds[part]..pos.at];
        ((pos.line, part), before.graphemes(true).map(width).sum())
    }

    /// The position on that screen line closest to the column.
    pub(super) fn at_spot(&self, (line, part): (usize, usize), col: usize) -> Pos {
        let folds = self.folds(line);
        let part = part.min(folds.len() - 1);
        let text = &self.text.lines[line];
        let end = folds.get(part + 1).copied();
        let row = &text[folds[part]..end.unwrap_or(text.len())];
        let (mut at, mut used) = (folds[part], 0);
        for g in row.graphemes(true) {
            let last = end == Some(at + g.len());
            // After the last letter already belongs to the next screen line.
            if used + width(g) > col || last {
                break;
            }
            used += width(g);
            at += g.len();
        }
        Pos { line, at }
    }

    /// Move by this many screen lines, stopping at the start or end of the text.
    pub(super) fn walk(&self, mut at: (usize, usize), rows: isize) -> (usize, usize) {
        let mut left = rows.unsigned_abs();
        while left > 0 {
            if rows < 0 {
                let step = left.min(at.1);
                (at.1, left) = (at.1 - step, left - step);
                if left > 0 {
                    if at.0 == 0 {
                        break;
                    }
                    at = (at.0 - 1, self.folds(at.0 - 1).len() - 1);
                    left -= 1;
                }
            } else {
                let room = (self.folds(at.0).len() - 1).saturating_sub(at.1);
                let step = left.min(room);
                (at.1, left) = (at.1 + step, left - step);
                if left > 0 {
                    if at.0 + 1 == self.text.lines.len() {
                        break;
                    }
                    at = (at.0 + 1, 0);
                    left -= 1;
                }
            }
        }
        at
    }

    /// The cursor moves up or down, keeping its column even across short lines.
    pub(super) fn rows(&mut self, rows: isize, select: bool) {
        let (from, col) = self.spot(self.cursor);
        let goal = self.goal.unwrap_or(col);
        let to = self.walk(from, rows);
        let pos = match (to == from, rows < 0) {
            (true, true) => Pos::default(),
            (true, false) => self.text.end(),
            _ => self.at_spot(to, goal),
        };
        self.go(pos, select);
        self.goal = Some(goal);
    }
}
