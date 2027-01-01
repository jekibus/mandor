//! Questions about unsaved files.

use crate::language::{say, t};
use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

const WIDTH: u16 = 60;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Save,
    Discard,
    Cancel,
    /// Replace what is on disk with the user's text.
    Overwrite,
    /// Drop the user's text and use what is on disk.
    Reload,
}

pub enum Kind {
    /// A tab is closed while it has unsaved text.
    Close,
    /// The file on disk changed since it was opened.
    Changed,
    /// A new file: ask for its name, starting from this folder.
    Name(PathBuf),
}

pub struct Ask {
    /// The tab in question.
    pub key: u64,
    pub kind: Kind,
    /// Close the tab once it is saved.
    pub closing: bool,
    pub input: String,
    pub error: String,
    title: String,
    hits: Vec<(Choice, Rect)>,
}

impl Ask {
    pub fn new(key: u64, kind: Kind, name: &str, closing: bool) -> Self {
        let title = match kind {
            Kind::Close => say!(" Save {}? ", name),
            Kind::Changed => say!(" {} was changed on disk ", name),
            Kind::Name(_) => say!(" Save {} as ", name),
        };
        Self {
            key,
            kind,
            closing,
            input: String::new(),
            error: String::new(),
            title,
            hits: Vec::new(),
        }
    }

    pub fn paste(&mut self, text: &str) {
        let text = text.trim().chars().filter(|c| !c.is_control());
        self.input.extend(text);
    }

    pub fn on_key(&mut self, k: &KeyEvent) -> Option<Choice> {
        let typing = matches!(self.kind, Kind::Name(_));
        let changed = matches!(self.kind, Kind::Changed);
        match k.code {
            KeyCode::Esc => return Some(Choice::Cancel),
            KeyCode::Enter if typing => return Some(Choice::Save),
            KeyCode::Backspace => {
                self.input.pop();
            }
            KeyCode::Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => {
                self.input.clear();
            }
            KeyCode::Char(c) if typing && (k.modifiers - KeyModifiers::SHIFT).is_empty() => {
                self.input.push(c);
                self.error.clear();
            }
            KeyCode::Char('o' | 'O') if changed => return Some(Choice::Overwrite),
            KeyCode::Char('r' | 'R') if changed => return Some(Choice::Reload),
            _ if changed => {}
            KeyCode::Char('s' | 'S') if !typing => return Some(Choice::Save),
            KeyCode::Char('d' | 'D') if !typing => return Some(Choice::Discard),
            _ => {}
        }
        None
    }

    pub fn click(&self, pos: Position) -> Option<Choice> {
        let hit = self.hits.iter().find(|(_, area)| area.contains(pos));
        hit.map(|(choice, _)| *choice)
    }

    pub fn draw(&mut self, f: &mut Frame) {
        let size = (Constraint::Length(WIDTH), Constraint::Length(7));
        let area = f.area().centered(size.0, size.1);
        f.render_widget(Clear, area);
        let block = Block::bordered().title(self.title.as_str());
        let inner = block.inner(area);
        f.render_widget(block, area);
        let row = |y: u16, height: u16| {
            let width = inner.width.saturating_sub(2);
            Rect::new(inner.x + 1, inner.y + y, width, height).intersection(inner)
        };
        let buttons = match &self.kind {
            Kind::Close => {
                let text = t("Your changes will be lost if you discard them.");
                f.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), row(0, 3));
                vec![
                    (Choice::Save, t("[S SAVE]")),
                    (Choice::Discard, t("[D DISCARD]")),
                ]
            }
            Kind::Changed => {
                let text = t("OVERWRITE replaces it with your version. \
                            RELOAD drops your changes and shows the version on disk.");
                f.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), row(0, 3));
                vec![
                    (Choice::Overwrite, t("[O OVERWRITE]")),
                    (Choice::Reload, t("[R RELOAD]")),
                ]
            }
            Kind::Name(dir) => {
                let room = usize::from(row(0, 1).width);
                let dir = crate::text::short_path(dir, "\0".as_ref(), room.saturating_sub(4));
                f.render_widget(Paragraph::new(say!("in {}/", dir)).dim(), row(0, 1));
                let input = row(1, 1);
                // The end of it must be visible while typing.
                let typed = crate::text::short_path(self.input.as_ref(), "\0".as_ref(), room - 8);
                let width = Line::from(typed.as_str()).width() as u16;
                f.render_widget(Paragraph::new(format!("Name: {typed}")), input);
                f.set_cursor_position((input.x + 6 + width, input.y));
                let error = Paragraph::new(self.error.as_str()).light_red();
                f.render_widget(error, row(2, 1));
                vec![(Choice::Save, t("[ENTER SAVE]"))]
            }
        };
        let all = buttons
            .into_iter()
            .chain([(Choice::Cancel, t("[ESC CANCEL]"))]);
        let mut x = inner.x + 1;
        self.hits.clear();
        for (choice, text) in all {
            let place = Rect::new(x, inner.y + 4, text.len() as u16, 1).intersection(inner);
            x += text.len() as u16 + 2;
            f.render_widget(Paragraph::new(text), place);
            self.hits.push((choice, place));
        }
    }
}
