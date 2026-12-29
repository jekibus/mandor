//! The content being edited, line by line.

use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

/// Cursor position: the line, and the byte within that line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Pos {
    pub line: usize,
    pub at: usize,
}

/// Always has at least one line.
pub struct Text {
    pub lines: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Class {
    Space,
    Word,
    Other,
}

fn class(text: &str) -> Class {
    match text.chars().next() {
        Some(c) if c.is_whitespace() => Class::Space,
        Some(c) if c.is_alphanumeric() || c == '_' => Class::Word,
        _ => Class::Other,
    }
}

/// The position after `text` is written starting at `from`.
pub fn after(from: Pos, text: &str) -> Pos {
    match text.rfind('\n') {
        Some(i) => Pos {
            line: from.line + text.matches('\n').count(),
            at: text.len() - i - 1,
        },
        None => Pos {
            line: from.line,
            at: from.at + text.len(),
        },
    }
}

impl Text {
    pub fn new(text: &str) -> Self {
        Self {
            lines: text.split('\n').map(String::from).collect(),
        }
    }

    pub fn whole(&self) -> String {
        self.lines.join("\n")
    }

    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(String::is_empty) && self.lines.len() == 1
    }

    pub fn end(&self) -> Pos {
        let line = self.lines.len() - 1;
        Pos {
            line,
            at: self.lines[line].len(),
        }
    }

    /// The nearest position that still exists.
    pub fn clamp(&self, pos: Pos) -> Pos {
        let line = pos.line.min(self.lines.len() - 1);
        let text = &self.lines[line];
        let mut at = pos.at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        Pos { line, at }
    }

    pub fn slice(&self, from: Pos, to: Pos) -> String {
        if from.line == to.line {
            return self.lines[from.line][from.at..to.at].into();
        }
        let mut out = self.lines[from.line][from.at..].to_string();
        for line in &self.lines[from.line + 1..to.line] {
            out.push('\n');
            out.push_str(line);
        }
        out.push('\n');
        out.push_str(&self.lines[to.line][..to.at]);
        out
    }

    pub fn replace(&mut self, from: Pos, to: Pos, text: &str) {
        let head = &self.lines[from.line][..from.at];
        let tail = &self.lines[to.line][to.at..];
        let joined = format!("{head}{text}{tail}");
        let new = joined.split('\n').map(String::from);
        self.lines.splice(from.line..=to.line, new);
    }

    pub fn left(&self, pos: Pos) -> Pos {
        let before = &self.lines[pos.line][..pos.at];
        match before.graphemes(true).next_back() {
            Some(g) => Pos {
                at: pos.at - g.len(),
                ..pos
            },
            None if pos.line > 0 => Pos {
                line: pos.line - 1,
                at: self.lines[pos.line - 1].len(),
            },
            None => pos,
        }
    }

    pub fn right(&self, pos: Pos) -> Pos {
        let rest = &self.lines[pos.line][pos.at..];
        match rest.graphemes(true).next() {
            Some(g) => Pos {
                at: pos.at + g.len(),
                ..pos
            },
            None if pos.line + 1 < self.lines.len() => Pos {
                line: pos.line + 1,
                at: 0,
            },
            None => pos,
        }
    }

    /// Start of the previous word. At the start of a line, go to the end of the line above.
    pub fn word_left(&self, pos: Pos) -> Pos {
        let before = &self.lines[pos.line][..pos.at];
        let trimmed = before.trim_end();
        if before.is_empty() {
            return self.left(pos);
        }
        let mut all = trimmed.graphemes(true).rev().peekable();
        let kind = all.peek().map(|g| class(g));
        let size: usize = all
            .take_while(|g| Some(class(g)) == kind)
            .map(str::len)
            .sum();
        Pos {
            at: trimmed.len() - size,
            ..pos
        }
    }

    /// End of the next word. At the end of a line, go to the start of the line below.
    pub fn word_right(&self, pos: Pos) -> Pos {
        let rest = &self.lines[pos.line][pos.at..];
        if rest.is_empty() {
            return self.right(pos);
        }
        let word = rest.trim_start();
        let mut all = word.graphemes(true).peekable();
        let kind = all.peek().map(|g| class(g));
        let size: usize = all
            .take_while(|g| Some(class(g)) == kind)
            .map(str::len)
            .sum();
        Pos {
            at: pos.at + rest.len() - word.len() + size,
            ..pos
        }
    }

    /// Word boundaries at this position, for a double click.
    pub fn word_at(&self, pos: Pos) -> (Pos, Pos) {
        let line = &self.lines[pos.line];
        let kind = line[pos.at..].graphemes(true).next().map(class);
        let same = |g: &&str| Some(class(g)) == kind;
        let before = line[..pos.at].graphemes(true).rev().take_while(same);
        let behind = line[pos.at..].graphemes(true).take_while(same);
        let (left, right): (usize, usize) =
            (before.map(str::len).sum(), behind.map(str::len).sum());
        let at = |at| Pos { at, ..pos };
        (at(pos.at - left), at(pos.at + right))
    }

    /// Spaces or tabs at the start of a line.
    pub fn indent(&self, line: usize) -> &str {
        let text = &self.lines[line];
        &text[..text.len() - text.trim_start_matches([' ', '\t']).len()]
    }

    /// One indentation step, following this file's content.
    pub fn step(&self) -> String {
        let indents = (0..self.lines.len()).map(|i| self.indent(i));
        let first = indents.into_iter().find(|i| i.len() > 1 || *i == "\t");
        match first {
            Some(i) if i.starts_with('\t') => "\t".into(),
            Some(i) if i.len() == 2 => "  ".into(),
            _ => "    ".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(line: usize, at: usize) -> Pos {
        Pos { line, at }
    }

    #[test]
    fn replaces_across_lines() {
        let mut text = Text::new("soft\ndim\ntire");
        assert_eq!(text.slice(pos(0, 2), pos(2, 1)), "ft\ndim\nt");
        text.replace(pos(0, 2), pos(2, 1), "X\nY");
        assert_eq!(text.whole(), "soX\nYire");
        assert_eq!(after(pos(0, 2), "X\nY"), pos(1, 1));
        assert_eq!(after(pos(0, 2), "XY"), pos(0, 4));
        assert_eq!(text.clamp(pos(9, 9)), pos(1, 4));
    }

    #[test]
    fn moves_by_what_people_see() {
        let text = Text::new("a👨‍👩‍👧é\nfoo_1 += bar");
        let family = "👨‍👩‍👧".len();
        assert_eq!(text.right(pos(0, 1)), pos(0, 1 + family));
        assert_eq!(text.left(pos(0, 1 + family)), pos(0, 1));
        assert_eq!(text.left(pos(1, 0)), text.right(pos(0, 1 + family)));
        assert_eq!(text.word_right(pos(1, 0)), pos(1, 5));
        assert_eq!(text.word_right(pos(1, 5)), pos(1, 8));
        assert_eq!(text.word_left(pos(1, 8)), pos(1, 6));
        assert_eq!(text.word_left(pos(1, 6)), pos(1, 0));
        assert_eq!(text.word_at(pos(1, 2)), (pos(1, 0), pos(1, 5)));
        assert_eq!(text.clamp(pos(0, 3)), pos(0, 1));
    }

    #[test]
    fn follows_the_indent_of_the_file() {
        assert_eq!(Text::new("a\n  b").step(), "  ");
        assert_eq!(Text::new("a\n\tb").step(), "\t");
        assert_eq!(Text::new("a").step(), "    ");
    }
}
