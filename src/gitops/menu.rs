//! Right-click menus for commits and changed files.

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph};

use super::{Kind, Op, Ref};
use crate::language::{say, t};
use crate::text::clip;

const WIDTH: usize = 36;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// Open the commit.
    Commit(String),
    Copy(String),
    /// Ask for a name first.
    Branch(String),
    Tag(String),
    Diff(String),
    File(String),
    Do(Op),
}

/// `None` is a divider.
type Row = Option<(String, Item)>;

pub struct Menu {
    title: String,
    rows: Vec<Row>,
    at: Position,
    selected: usize,
    first: usize,
    list: Rect,
    area: Rect,
}

impl Menu {
    fn new(title: String, rows: Vec<Row>, at: Position) -> Self {
        Self {
            title,
            rows,
            at,
            selected: 0,
            first: 0,
            list: Rect::ZERO,
            area: Rect::ZERO,
        }
    }

    /// `own`: a project folder of the user. For workers the menu only looks.
    pub fn commit(id: &str, refs: &[Ref], own: bool, at: Position) -> Self {
        let item = |text: &str, item| Some((text.to_string(), item));
        let mut rows = vec![
            item(t("VIEW DIFF"), Item::Commit(id.into())),
            item(t("COPY SHA"), Item::Copy(id.into())),
        ];
        if own {
            rows.push(item(t("CREATE BRANCH..."), Item::Branch(id.into())));
            rows.push(item(t("CREATE TAG..."), Item::Tag(id.into())));
            let count = rows.len();
            for r in refs {
                let mut add = |verb: &str, op: fn(Ref) -> Op| {
                    let text = format!("{verb} {}", r.name);
                    rows.push(Some((text, Item::Do(op(r.clone())))));
                };
                if !r.current {
                    add(t("MERGE"), Op::Merge);
                    add(t("SWITCH"), Op::Switch);
                }
                if r.kind != Kind::Remote {
                    add(t("PUSH"), Op::Push);
                }
            }
            if rows.len() > count {
                rows.insert(count, None);
            }
            rows.push(None);
            rows.push(item(t("REVERT"), Item::Do(Op::Revert(id.into()))));
            rows.push(item(t("RESET SOFT"), Item::Do(Op::Soft(id.into()))));
            rows.push(item(t("RESET HARD  !!"), Item::Do(Op::Hard(id.into()))));
        }
        Self::new(say!(" Commit {} ", id), rows, at)
    }

    pub fn change(path: &str, at: Position) -> Self {
        let discard = Item::Do(Op::Discard(vec![path.into()]));
        let rows = [
            (t("VIEW DIFF"), Item::Diff(path.into())),
            (t("OPEN FILE"), Item::File(path.into())),
            (t("DISCARD..."), discard),
        ];
        let rows = rows.map(|(text, item)| Some((text.to_string(), item)));
        let name = path.rsplit('/').next().unwrap_or(path);
        Self::new(format!(" {} ", clip(name, WIDTH - 4)), rows.into(), at)
    }

    fn step(&mut self, down: bool) {
        let real = |i: &usize| self.rows[*i].is_some();
        let next = match down {
            true => (self.selected + 1..self.rows.len()).find(real),
            false => (0..self.selected).rev().find(real),
        };
        self.selected = next.unwrap_or(self.selected);
    }

    /// `None`: stays open. `Some(None)`: close without choosing.
    pub fn on_key(&mut self, k: &KeyEvent) -> Option<Option<Item>> {
        match k.code {
            KeyCode::Esc => return Some(None),
            KeyCode::Up => self.step(false),
            KeyCode::Down => self.step(true),
            KeyCode::Enter => return Some(self.pick(self.selected)),
            _ => {}
        }
        None
    }

    fn pick(&self, row: usize) -> Option<Item> {
        let row = self.rows.get(row)?.as_ref()?;
        Some(row.1.clone())
    }

    pub fn click(&self, pos: Position) -> Option<Option<Item>> {
        if !self.area.contains(pos) {
            return Some(None);
        }
        let row = self.first + usize::from(pos.y.checked_sub(self.list.y)?);
        self.list.contains(pos).then_some(())?;
        self.pick(row).map(Some)
    }

    pub fn scroll(&mut self, down: bool) {
        self.step(down);
    }

    pub fn draw(&mut self, f: &mut Frame) {
        let full = f.area();
        let widest = self.rows.iter().flatten().map(|(t, _)| t.chars().count());
        let widest = widest.chain([self.title.chars().count()]).max();
        let width = widest.unwrap_or(0).min(WIDTH) as u16 + 4;
        let height = (self.rows.len() as u16 + 2).min(full.height);
        // Shifted so that it always fits on screen.
        let x = self.at.x.min(full.width.saturating_sub(width));
        let y = self.at.y.min(full.height.saturating_sub(height));
        self.area = Rect::new(x, y, width, height).intersection(full);
        f.render_widget(Clear, self.area);
        let block = Block::bordered().title(self.title.as_str());
        self.list = block.inner(self.area);
        f.render_widget(block, self.area);
        let room = usize::from(self.list.height).max(1);
        let least = (self.selected + 1).saturating_sub(room);
        self.first = self.first.clamp(least, self.selected);
        let rows = self.rows.iter().enumerate().skip(self.first).take(room);
        let lines = rows.map(|(i, row)| match row {
            None => Line::from("─".repeat(usize::from(self.list.width))).dim(),
            Some((text, _)) => {
                let line = Line::from(format!(" {} ", clip(text, WIDTH)));
                if i == self.selected {
                    line.reversed()
                } else {
                    line
                }
            }
        });
        f.render_widget(Paragraph::new(lines.collect::<Vec<_>>()), self.list);
    }
}
