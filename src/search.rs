//! Popup for finding sessions, old leaders, and files.

mod found;
mod query;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph};

pub use self::found::{files, text};
use self::found::{has_all, words};
pub use self::query::Query;
use crate::files::Hit;
use crate::language::{say, t};
use crate::text::{clip, short_path};

const ROWS: usize = 12;
const WIDTH: u16 = 76;

/// What is being searched.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Kind {
    /// Open sessions, old leaders, and files.
    #[default]
    Open,
    /// Files of the open session.
    File,
    /// Base branch in the Inbox.
    Branch,
    /// A branch of a new PR.
    Pull,
    /// Issues or PRs in the right column.
    Item,
    /// Status of the issues to show in the right column.
    Status,
}

#[derive(Default)]
pub struct Search {
    pub kind: Kind,
    /// File contents are still being searched.
    pub busy: bool,
    pub query: Query,
    selected: usize,
    popup: Rect,
    list: Rect,
    close: Rect,
}

#[derive(Clone)]
pub enum Target {
    Session(usize),
    Leader(String),
    Branch(String),
    Item(u64),
    /// `None` shows all issues.
    Status(Option<String>),
    File(String),
    Text(Hit),
}

pub struct Entry {
    pub text: String,
    pub target: Target,
}

pub enum Outcome {
    Stay,
    Close,
    Open(Target),
}

impl Search {
    pub fn branches() -> Self {
        Self {
            kind: Kind::Branch,
            ..Self::default()
        }
    }

    pub fn pulls() -> Self {
        Self {
            kind: Kind::Pull,
            ..Self::default()
        }
    }

    pub fn files() -> Self {
        Self {
            kind: Kind::File,
            ..Self::default()
        }
    }

    /// Use what was typed. The selection goes back to the top if the list changed.
    pub fn apply(&mut self) {
        if self.query.apply() {
            self.selected = 0;
        }
    }

    pub fn items() -> Self {
        Self {
            kind: Kind::Item,
            ..Self::default()
        }
    }

    pub fn statuses() -> Self {
        Self {
            kind: Kind::Status,
            ..Self::default()
        }
    }

    fn matches<'a>(&self, entries: &'a [Entry]) -> Vec<&'a Entry> {
        let words = words(self.query.applied());
        let all = entries.iter();
        // File contents were already matched while searching.
        let done = |e: &Entry| matches!(e.target, Target::Text(_));
        all.filter(|e| done(e) || has_all(&e.text.to_lowercase(), &words))
            .collect()
    }

    fn first_row(&self) -> usize {
        self.selected.saturating_sub(ROWS - 1)
    }

    pub fn paste(&mut self, text: &str) {
        self.query.paste(text);
    }

    pub fn on_key(&mut self, k: &KeyEvent, entries: &[Entry]) -> Outcome {
        let found = self.matches(entries);
        match k.code {
            KeyCode::Esc | KeyCode::F(4) => return Outcome::Close,
            KeyCode::Enter => {
                return found
                    .get(self.selected)
                    .map_or(Outcome::Stay, |i| Outcome::Open(i.target.clone()));
            }
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down if self.selected + 1 < found.len() => self.selected += 1,
            KeyCode::Backspace => self.query.pop(),
            KeyCode::Char(c)
                if !k
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.query.push(c);
            }
            _ => {}
        }
        Outcome::Stay
    }

    pub fn on_mouse(&mut self, m: &MouseEvent, entries: &[Entry]) -> Outcome {
        let pos = Position::new(m.column, m.row);
        let found = self.matches(entries);
        match m.kind {
            MouseEventKind::ScrollUp => self.selected = self.selected.saturating_sub(1),
            MouseEventKind::ScrollDown if self.selected + 1 < found.len() => self.selected += 1,
            MouseEventKind::Down(_) if self.close.contains(pos) || !self.popup.contains(pos) => {
                return Outcome::Close;
            }
            MouseEventKind::Down(_) if self.list.contains(pos) => {
                let row = self.first_row() + usize::from(pos.y - self.list.y);
                return found
                    .get(row)
                    .map_or(Outcome::Stay, |i| Outcome::Open(i.target.clone()));
            }
            _ => {}
        }
        Outcome::Stay
    }

    pub fn draw(&mut self, f: &mut Frame, entries: &[Entry]) {
        let size = (
            Constraint::Length(WIDTH),
            Constraint::Length(ROWS as u16 + 4),
        );
        self.popup = f.area().centered(size.0, size.1);
        f.render_widget(Clear, self.popup);
        let block = Block::bordered().title(match self.kind {
            Kind::Branch => t(" Pick a base branch "),
            Kind::Pull => t(" Pick a branch "),
            Kind::Item => t(" Find an issue or PR "),
            Kind::Status => t(" Show issues with this status "),
            Kind::Open => t(" Find a session, leader, file, or text "),
            Kind::File => t(" Find a file or text "),
        });
        let inner = block.inner(self.popup);
        f.render_widget(block, self.popup);
        let row = |y: u16| Rect::new(inner.x, inner.y + y, inner.width, 1).intersection(inner);

        let input = row(0);
        f.render_widget(Paragraph::new(format!("> {}", self.query.text())), input);
        let cursor = input.x + 2 + Line::from(self.query.text()).width() as u16;
        f.set_cursor_position((cursor.min(input.right()), input.y));

        let found = self.matches(entries);
        self.selected = self.selected.min(found.len().saturating_sub(1));
        self.list = Rect::new(inner.x, inner.y + 1, inner.width, ROWS as u16).intersection(inner);
        let mut lines = Vec::new();
        let shown = found.iter().enumerate().skip(self.first_row()).take(ROWS);
        for (n, entry) in shown {
            let line = Line::from(match &entry.target {
                // The file name matters most, so the front of the path is cut.
                Target::File(path) => {
                    let room = usize::from(inner.width).saturating_sub(8);
                    let path = short_path(path.as_ref(), "\0".as_ref(), room);
                    say!(" file  {}", path)
                }
                Target::Text(hit) => {
                    let room = usize::from(inner.width).saturating_sub(9);
                    let line = format!(":{}", hit.line);
                    let path = short_path(hit.path.as_ref(), "\0".as_ref(), room / 2);
                    let used = path.chars().count() + line.len();
                    let text = clip(&entry.text, room.saturating_sub(used));
                    say!(" text  {}{}  {}", path, line, text)
                }
                _ => format!(" {}", entry.text),
            });
            lines.push(if n == self.selected {
                line.reversed()
            } else {
                line
            });
        }
        if self.busy && lines.len() < ROWS {
            lines.push(Line::from(t(" searching in files...")).dim());
        }
        if lines.is_empty() {
            lines.push(Line::from(t(" no matches")).dim());
        }
        f.render_widget(Paragraph::new(lines), self.list);

        self.close = Rect {
            width: 12,
            ..row(ROWS as u16 + 1)
        }
        .intersection(inner);
        f.render_widget(Paragraph::new(t("[ESC CLOSE]")), self.close);
    }
}
