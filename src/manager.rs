//! Popup with all workers: reopen or delete.

use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::language::{say, t};
use crate::store::Worker;

const CLOSE: &str = "[ESC CLOSE]";
const DELETE: &str = "[DEL]";

pub struct Row {
    pub worker: Worker,
    /// Summary of changes and size. Empty while still being counted.
    pub state: String,
}

#[derive(Default)]
pub struct Manager {
    pub rows: Vec<Row>,
    selected: usize,
    first: usize,
    hits: Vec<(usize, Rect, Rect)>,
    close: Rect,
}

pub enum Outcome {
    Stay,
    Close,
    Open(Worker),
    Delete(Worker),
}

impl Manager {
    pub fn new(workers: Vec<Worker>) -> Self {
        let row = |worker| Row {
            worker,
            state: String::new(),
        };
        Self {
            rows: workers.into_iter().rev().map(row).collect(),
            ..Self::default()
        }
    }

    /// `alive` holds the IDs of workers whose session is running.
    pub fn draw(&mut self, f: &mut Frame, alive: &[String]) {
        let area = f.area();
        let height = (self.rows.len() * 3 + 5).clamp(9, 40) as u16;
        let area = area.centered(Constraint::Max(90), Constraint::Max(height));
        f.render_widget(Clear, area);
        let block = Block::bordered().title(say!(" Workers ({}) ", self.rows.len()));
        let inner = block.inner(area);
        f.render_widget(block, area);

        let room = usize::from(inner.height.saturating_sub(2) / 3).max(1);
        self.selected = self.selected.min(self.rows.len().saturating_sub(1));
        self.first = self.first.min(self.selected);
        self.first = self.first.max((self.selected + 1).saturating_sub(room));
        self.hits.clear();
        if self.rows.is_empty() {
            let text = Paragraph::new(t(" No workers yet.")).dim();
            f.render_widget(text, inner);
        }
        for (n, row) in self.rows.iter().enumerate().skip(self.first).take(room) {
            let y = inner.y + ((n - self.first) * 3) as u16;
            let line = |y: u16| Rect::new(inner.x, y, inner.width, 1).intersection(inner);
            let w = &row.worker;
            let (dot, color) = match alive.contains(&w.session_id) {
                true => (" ● ", Color::Green),
                false => (" ○ ", Color::DarkGray),
            };
            let style = match n == self.selected {
                true => Style::new().bold().reversed(),
                false => Style::new(),
            };
            let name = Span::styled(format!(" {} ", w.name), style);
            f.render_widget(Line::from(vec![Span::styled(dot, color), name]), line(y));
            let project = w.project.file_name().unwrap_or_default().to_string_lossy();
            let state = match row.state.as_str() {
                "" => t("checking..."),
                state => state,
            };
            let info = format!(
                "    {project} · {} · {} · {state}",
                w.branch_label(),
                w.account
            );
            f.render_widget(Line::from(info).dim(), line(y + 1));
            let x = inner.right().saturating_sub(t(DELETE).len() as u16 + 1);
            let delete = Rect::new(x, y, t(DELETE).len() as u16, 1).intersection(inner);
            f.render_widget(Paragraph::new(t(DELETE)).light_red(), delete);
            let whole = Rect {
                height: 2,
                ..line(y)
            }
            .intersection(inner);
            self.hits.push((n, whole, delete));
        }
        let y = inner.bottom().saturating_sub(1);
        self.close = Rect::new(inner.x + 1, y, t(CLOSE).len() as u16, 1).intersection(inner);
        f.render_widget(Paragraph::new(t(CLOSE)), self.close);
        let hint = Rect::new(inner.x + 15, y, inner.width.saturating_sub(15), 1);
        let text = Paragraph::new(t("click or Enter: open   x: delete")).dim();
        f.render_widget(text, hint.intersection(inner));
    }

    fn row(&self, n: usize, act: fn(Worker) -> Outcome) -> Outcome {
        let row = self.rows.get(n);
        row.map_or(Outcome::Stay, |r| act(r.worker.clone()))
    }

    pub fn on_key(&mut self, k: &KeyEvent) -> Outcome {
        match k.code {
            KeyCode::Esc | KeyCode::F(7) => return Outcome::Close,
            KeyCode::Up => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down => self.selected += 1,
            KeyCode::Enter => return self.row(self.selected, Outcome::Open),
            KeyCode::Char('x' | 'X') | KeyCode::Delete => {
                return self.row(self.selected, Outcome::Delete);
            }
            _ => {}
        }
        Outcome::Stay
    }

    pub fn on_mouse(&mut self, m: &MouseEvent) -> Outcome {
        let pos = Position::new(m.column, m.row);
        match m.kind {
            MouseEventKind::ScrollUp => self.selected = self.selected.saturating_sub(1),
            MouseEventKind::ScrollDown => self.selected += 1,
            MouseEventKind::Down(_) if self.close.contains(pos) => return Outcome::Close,
            MouseEventKind::Down(_) => {
                let hit = self.hits.iter().find(|(_, whole, _)| whole.contains(pos));
                if let Some(&(n, _, delete)) = hit {
                    self.selected = n;
                    return match delete.contains(pos) {
                        true => self.row(n, Outcome::Delete),
                        false => self.row(n, Outcome::Open),
                    };
                }
            }
            _ => {}
        }
        Outcome::Stay
    }
}
