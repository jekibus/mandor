//! Editor keys, following Zed.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers as Mods};

use super::{Editor, Pos, clipboard};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    Stay,
    Save,
    New,
    Close,
}

impl Editor {
    pub fn on_key(&mut self, k: &KeyEvent) -> Outcome {
        let shift = k.modifiers.contains(Mods::SHIFT);
        let cmd = k.modifiers.contains(Mods::SUPER);
        let ctrl = k.modifiers.contains(Mods::CONTROL) || cmd;
        let word = k.modifiers.contains(Mods::ALT) || ctrl && !cmd;
        let (here, text) = (self.cursor, &self.text);
        match k.code {
            KeyCode::Char(c) if ctrl => return self.shortcut(c, shift),
            KeyCode::Char('b') if word => self.go(text.word_left(here), shift),
            KeyCode::Char('f') if word => self.go(text.word_right(here), shift),
            KeyCode::Char('d') if word => self.erase(text.word_right(here)),
            KeyCode::Char(_) if word => {}
            KeyCode::Char(c) => self.insert(c.encode_utf8(&mut [0; 4])),
            KeyCode::Enter => {
                let from = self.selection().map_or(here, |(from, _)| from);
                let indent = self.text.indent(from.line);
                let indent = &indent[..indent.len().min(from.at)];
                self.insert(&format!("\n{indent}"));
            }
            KeyCode::Tab if self.selection().is_some_and(|(a, b)| a.line < b.line) => {
                self.indent();
            }
            KeyCode::Tab => self.insert(&self.text.step()),
            KeyCode::BackTab => self.outdent(),
            KeyCode::Backspace if cmd => self.erase(Pos { at: 0, ..here }),
            KeyCode::Backspace if word => self.erase(text.word_left(here)),
            KeyCode::Backspace => self.erase(text.left(here)),
            KeyCode::Delete if word => self.erase(text.word_right(here)),
            KeyCode::Delete => self.erase(text.right(here)),
            KeyCode::Up if word && !ctrl => self.move_lines(false),
            KeyCode::Down if word && !ctrl => self.move_lines(true),
            KeyCode::Up if cmd => self.go(Pos::default(), shift),
            KeyCode::Down if cmd => self.go(text.end(), shift),
            KeyCode::Up => self.rows(-1, shift),
            KeyCode::Down => self.rows(1, shift),
            KeyCode::PageUp => self.rows(-self.page(), shift),
            KeyCode::PageDown => self.rows(self.page(), shift),
            KeyCode::Left if cmd => self.go(self.line_start(), shift),
            KeyCode::Right if cmd => self.go(self.line_end(), shift),
            KeyCode::Left if word => self.go(text.word_left(here), shift),
            KeyCode::Right if word => self.go(text.word_right(here), shift),
            KeyCode::Left => {
                let edge = self.selection().filter(|_| !shift).map(|(from, _)| from);
                self.go(edge.unwrap_or(text.left(here)), shift);
            }
            KeyCode::Right => {
                let edge = self.selection().filter(|_| !shift).map(|(_, to)| to);
                self.go(edge.unwrap_or(text.right(here)), shift);
            }
            KeyCode::Home if ctrl => self.go(Pos::default(), shift),
            KeyCode::End if ctrl => self.go(text.end(), shift),
            KeyCode::Home => self.go(self.line_start(), shift),
            KeyCode::End => self.go(self.line_end(), shift),
            KeyCode::Esc => self.anchor = None,
            _ => {}
        }
        Outcome::Stay
    }

    fn shortcut(&mut self, c: char, shift: bool) -> Outcome {
        let redo = shift || c.is_uppercase();
        match c.to_ascii_lowercase() {
            's' => return Outcome::Save,
            'n' => return Outcome::New,
            'w' => return Outcome::Close,
            'a' => {
                self.go(self.text.end(), false);
                self.anchor = Some(Pos::default());
            }
            'c' => self.copy(false),
            'x' => self.copy(true),
            'v' => self.paste(&clipboard::paste()),
            'z' if redo => self.redo(),
            'z' => self.undo(),
            'y' => self.redo(),
            // Terminals send Cmd+Delete as ^U, and Ctrl+Backspace as ^H.
            'u' => self.erase(Pos {
                at: 0,
                ..self.cursor
            }),
            'k' => self.erase(self.line_end()),
            'h' => self.erase(self.text.word_left(self.cursor)),
            _ => {}
        }
        Outcome::Stay
    }

    /// Without a selection, the whole line is copied.
    fn copy(&mut self, cut: bool) {
        let line = self.cursor.line;
        let (from, to) = self.selection().unwrap_or_else(|| {
            let next = Pos {
                line: line + 1,
                at: 0,
            };
            let last = line + 1 == self.text.lines.len();
            let to = if last { self.text.end() } else { next };
            (Pos { line, at: 0 }, to)
        });
        clipboard::copy(&self.text.slice(from, to));
        if cut {
            self.edit(from, to, "");
        }
    }
}
