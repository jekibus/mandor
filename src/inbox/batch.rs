//! Popup to approve several proposals at once, with everything they contain.

use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::Stylize;
use ratatui::widgets::{Block, Clear, Paragraph};

use super::{body, head};
use crate::app::Proposal;
use crate::language::{say, t};

const CANCEL: &str = "[ESC CANCEL]";

#[derive(Debug, PartialEq)]
pub enum Answer {
    Stay,
    Cancel,
    Approve,
}

pub struct Batch {
    /// Each proposal as it is shown here. Only those that still look the same are approved.
    pub pages: Vec<String>,
    text: String,
    scroll: u16,
    cancel: Rect,
    approve: Rect,
}

/// All that the user sees of one proposal.
pub fn page(p: &Proposal) -> String {
    format!(
        "{}: {}\n{}\n\n{}",
        t(p.title()),
        p.label(),
        head(p),
        p.shown()
    )
}

impl Batch {
    /// `left`: how many proposals stay in the Inbox.
    pub fn new(proposals: &[&Proposal], left: usize) -> Self {
        let count = proposals.len();
        let mut text = String::new();
        for p in proposals {
            text += &format!("{}: {}\n", t(p.title()), p.label());
        }
        if left > 0 {
            text += &say!("\nNot included, to decide one by one: {}.\n", left);
        }
        let pages: Vec<_> = proposals.iter().map(|p| page(p)).collect();
        for (page, n) in pages.iter().zip(1..) {
            text += &say!("\n━━ {} of {} ━━\n{}\n", n, count, page.trim_end());
        }
        Self {
            pages,
            text,
            scroll: 0,
            cancel: Rect::ZERO,
            approve: Rect::ZERO,
        }
    }

    pub fn draw(&mut self, f: &mut Frame) {
        let area = f.area();
        let area = area.centered(Constraint::Max(110), Constraint::Percentage(90));
        f.render_widget(Clear, area);
        let count = self.pages.len();
        let block = Block::bordered().title(say!(" Approve these {}? ", count));
        let inner = block.inner(area);
        f.render_widget(block, area);
        let x = inner.x + 1;
        let place = Rect {
            x,
            width: inner.width.saturating_sub(2),
            height: inner.height.saturating_sub(2),
            ..inner
        };
        body(f, &self.text, place, &mut self.scroll);

        let y = inner.bottom().saturating_sub(1);
        let button = |x: u16, text: &str| Rect::new(x, y, text.len() as u16, 1).intersection(inner);
        let yes = say!("[Y APPROVE {}]", count);
        self.cancel = button(x, t(CANCEL));
        self.approve = button(x + t(CANCEL).len() as u16 + 2, &yes);
        f.render_widget(Paragraph::new(t(CANCEL)), self.cancel);
        f.render_widget(Paragraph::new(yes).green().bold(), self.approve);
    }

    pub fn on_key(&mut self, k: &KeyEvent) -> Answer {
        match k.code {
            KeyCode::Esc => return Answer::Cancel,
            KeyCode::Char('y' | 'Y') => return Answer::Approve,
            KeyCode::Up => self.scroll = self.scroll.saturating_sub(1),
            KeyCode::Down => self.scroll = self.scroll.saturating_add(1),
            KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(10),
            KeyCode::PageDown => self.scroll = self.scroll.saturating_add(10),
            _ => {}
        }
        Answer::Stay
    }

    pub fn on_mouse(&mut self, m: &MouseEvent) -> Answer {
        let pos = Position::new(m.column, m.row);
        match m.kind {
            MouseEventKind::ScrollUp => self.scroll = self.scroll.saturating_sub(2),
            MouseEventKind::ScrollDown => self.scroll = self.scroll.saturating_add(2),
            MouseEventKind::Down(_) if self.cancel.contains(pos) => return Answer::Cancel,
            MouseEventKind::Down(_) if self.approve.contains(pos) => return Answer::Approve,
            _ => {}
        }
        Answer::Stay
    }
}
