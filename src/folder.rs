//! Folder picker for adding projects, fully usable with a mouse.

use std::fs;
use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::search::Query;
use crate::text::short_path;

pub struct Browser {
    dir: PathBuf,
    home: PathBuf,
    names: Vec<String>,
    pub query: Query,
    selected: usize,
    first: usize,
    list: Rect,
    pick: Rect,
    cancel: Rect,
}

pub enum Outcome {
    Stay,
    Cancel,
    Pick(PathBuf),
}

impl Browser {
    pub fn new(dir: PathBuf, home: &Path) -> Self {
        let mut b = Self {
            dir: PathBuf::new(),
            home: home.to_path_buf(),
            names: Vec::new(),
            query: Query::default(),
            selected: 0,
            first: 0,
            list: Rect::ZERO,
            pick: Rect::ZERO,
            cancel: Rect::ZERO,
        };
        b.go(dir);
        b
    }

    fn go(&mut self, dir: PathBuf) {
        let entries = fs::read_dir(&dir).into_iter().flatten().flatten();
        self.names = entries
            .filter(|e| e.path().is_dir())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        self.names.sort_by_key(|n| n.to_lowercase());
        self.dir = dir;
        self.query.clear();
        (self.first, self.selected) = (0, 0);
    }

    /// Use what was typed.
    pub fn apply(&mut self) {
        if self.query.apply() {
            self.first = 0;
            // Straight to the first result, not to "..".
            let found = !self.query.applied().is_empty() && self.rows().len() > 1;
            self.selected = usize::from(found);
        }
    }

    /// Visible lines. Hidden folders appear if the search starts with a dot.
    fn rows(&self) -> Vec<&str> {
        let query = self.query.applied().to_lowercase();
        let hidden = query.starts_with('.');
        let names = self.names.iter().map(String::as_str);
        let shown = names.filter(|n| hidden || !n.starts_with('.'));
        let found = shown.filter(|n| n.to_lowercase().contains(&query));
        std::iter::once("..").chain(found).collect()
    }

    fn enter(&mut self, row: usize) {
        let target = match self.rows().get(row) {
            Some(&"..") => self.dir.parent().map(Path::to_path_buf),
            Some(name) => Some(self.dir.join(name)),
            None => None,
        };
        if let Some(dir) = target {
            self.go(dir);
        }
    }

    fn step(&mut self, down: bool) {
        let last = self.rows().len() - 1;
        self.selected = match down {
            true => (self.selected + 1).min(last),
            false => self.selected.saturating_sub(1),
        };
    }

    pub fn paste(&mut self, text: &str) {
        let clean = text.trim();
        let path = match clean.strip_prefix("~/") {
            Some(rest) => self.home.join(rest),
            None => PathBuf::from(clean),
        };
        if path.is_absolute() && path.is_dir() {
            self.go(path);
        } else {
            self.query.paste(clean);
        }
    }

    pub fn on_key(&mut self, k: &KeyEvent) -> Outcome {
        match k.code {
            KeyCode::Esc => return Outcome::Cancel,
            KeyCode::Tab => return Outcome::Pick(self.dir.clone()),
            // From what was typed, not from the list before the delay.
            KeyCode::Enter => {
                self.apply();
                self.enter(self.selected);
            }
            KeyCode::Up => self.step(false),
            KeyCode::Down => self.step(true),
            KeyCode::Backspace if self.query.text().is_empty() => self.enter(0),
            KeyCode::Backspace => self.query.pop(),
            KeyCode::Char(c) if (k.modifiers - KeyModifiers::SHIFT).is_empty() => {
                self.query.push(c);
            }
            _ => {}
        }
        Outcome::Stay
    }

    pub fn on_mouse(&mut self, m: &MouseEvent) -> Outcome {
        let pos = Position::new(m.column, m.row);
        match m.kind {
            MouseEventKind::ScrollUp => self.step(false),
            MouseEventKind::ScrollDown => self.step(true),
            MouseEventKind::Down(_) if self.cancel.contains(pos) => return Outcome::Cancel,
            MouseEventKind::Down(_) if self.pick.contains(pos) => {
                return Outcome::Pick(self.dir.clone());
            }
            MouseEventKind::Down(_) if self.list.contains(pos) => {
                self.enter(self.first + usize::from(pos.y - self.list.y));
            }
            _ => {}
        }
        Outcome::Stay
    }

    pub fn draw(&mut self, f: &mut Frame, popup: Rect) {
        f.render_widget(Clear, popup);
        let block = Block::bordered().title(" Add project: open its folder, then PICK ");
        let inner = block.inner(popup);
        f.render_widget(block, popup);
        let row = |y: u16| Rect::new(inner.x, inner.y + y, inner.width, 1).intersection(inner);
        let width = usize::from(inner.width);

        let path = short_path(&self.dir, &self.home, width.saturating_sub(1));
        f.render_widget(Paragraph::new(path).bold(), row(0));
        f.render_widget(
            Paragraph::new(format!("Find: {}", self.query.text())),
            row(1),
        );
        let cursor = inner.x + 6 + Line::from(self.query.text()).width() as u16;
        f.set_cursor_position((cursor.min(inner.right()), inner.y + 1));

        let height = inner.height.saturating_sub(4);
        self.list = Rect::new(inner.x, inner.y + 2, inner.width, height).intersection(inner);
        let height = usize::from(height).max(1);
        self.first = self
            .first
            .clamp((self.selected + 1).saturating_sub(height), self.selected);
        let rows = self.rows();
        let lines = rows.iter().enumerate().skip(self.first).take(height);
        let lines: Vec<Line> = lines
            .map(|(i, name)| {
                let line = Line::from(format!(" {name}/"));
                if i == self.selected {
                    line.reversed()
                } else {
                    line
                }
            })
            .collect();
        f.render_widget(Paragraph::new(lines), self.list);

        let name = self
            .dir
            .file_name()
            .map_or("/".into(), |n| n.to_string_lossy());
        let pick = format!("[TAB PICK {name}]");
        let bottom = row(inner.height.saturating_sub(1));
        let cancel = "[ESC CANCEL]";
        self.cancel = Rect {
            width: cancel.len() as u16,
            ..bottom
        }
        .intersection(bottom);
        let x = self.cancel.right() + 2;
        let pick_width = Line::from(pick.as_str()).width() as u16;
        self.pick = Rect::new(x, bottom.y, pick_width, 1).intersection(bottom);
        f.render_widget(Paragraph::new(cancel), self.cancel);
        f.render_widget(Paragraph::new(pick).green().bold(), self.pick);
    }
}
