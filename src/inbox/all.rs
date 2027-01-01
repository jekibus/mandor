//! A dialog with everything that waits for the user, one line per item.

use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::language::{say, t};
use crate::text::clip;

const CLOSE: &str = "[ESC CLOSE]";
const OPEN: &str = "[ENTER OPEN]";
const ALL: &str = "[A APPROVE ALL]";
const ALONE: &str = "No APPROVE ALL: it needs two that fit. New workers, runs, pushes, and PRs are decided one by one.";
/// The longest name written in full.
const NAME: usize = 24;

/// One question or proposal.
pub struct Entry {
    pub kind: &'static str,
    pub name: String,
    /// Since when it has been waiting.
    pub time: String,
    /// A short version of its content, cut if it does not fit.
    pub detail: String,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Stay,
    Close,
    Open(usize),
    ApproveAll,
}

#[derive(Default)]
pub struct List {
    selected: usize,
    /// First visible item.
    first: usize,
    /// The selection was just moved by keyboard, so it must be visible.
    follow: bool,
    room: usize,
    hits: Vec<(usize, Rect)>,
    open: Rect,
    close: Rect,
    all: Rect,
}

impl List {
    /// `several`: more than one can be approved together. `alone`: there are several proposals, but
    /// they must be decided one by one.
    pub fn draw(&mut self, f: &mut Frame, entries: &[Entry], several: bool, alone: bool) {
        let area = f.area();
        // The borders, an empty line, the buttons, and why one button is missing.
        let extra = u16::from(alone);
        let height = (entries.len() as u16 + 4 + extra).min(area.height * 9 / 10);
        let area = area.centered(Constraint::Max(110), Constraint::Length(height));
        f.render_widget(Clear, area);
        let block = Block::bordered().title(say!(" Inbox: {} waiting ", entries.len()));
        let inner = block.inner(area);
        f.render_widget(block, area);
        let row = |y: u16| Rect::new(inner.x + 1, y, inner.width.saturating_sub(2), 1);
        let width = usize::from(inner.width.saturating_sub(2));
        self.selected = self.selected.min(entries.len().saturating_sub(1));

        let widest = |size: fn(&Entry) -> usize| entries.iter().map(size).max().unwrap_or(0);
        let columns = (
            widest(|e| t(e.kind).len()),
            widest(|e| e.name.chars().count()).min(NAME),
        );
        let bottom = inner.bottom().saturating_sub(1 + extra);
        if alone {
            let place = row(bottom + 1).intersection(inner);
            f.render_widget(Paragraph::new(t(ALONE)).dim(), place);
        }
        self.room = usize::from(bottom.saturating_sub(inner.y + 1));
        if std::mem::take(&mut self.follow) {
            self.first = self
                .first
                .max((self.selected + 1).saturating_sub(self.room));
            self.first = self.first.min(self.selected);
        }
        let end = entries.len().saturating_sub(self.room);
        self.first = self.first.min(end);
        self.hits.clear();
        let shown = entries.iter().enumerate().skip(self.first).take(self.room);
        for ((i, entry), y) in shown.zip(inner.y..) {
            let line = line(entry, i == self.selected, columns, width);
            f.render_widget(Paragraph::new(line), row(y).intersection(inner));
            self.hits.push((i, row(y).intersection(inner)));
        }

        let button = |x: u16, text: &str| {
            let place = Rect::new(inner.x + 1 + x, bottom, text.len() as u16, 1);
            place.intersection(inner)
        };
        self.close = button(0, t(CLOSE));
        self.open = button(t(CLOSE).len() as u16 + 2, t(OPEN));
        f.render_widget(Paragraph::new(t(CLOSE)), self.close);
        f.render_widget(Paragraph::new(t(OPEN)).light_green().bold(), self.open);
        // Not above the button that approves in the next popup, because of double clicks.
        let mut from = (t(CLOSE).len() + t(OPEN).len() + 5) as u16;
        self.all = Rect::ZERO;
        if several {
            self.all = button(from, t(ALL));
            f.render_widget(Paragraph::new(t(ALL)).green().bold(), self.all);
            from += t(ALL).len() as u16 + 3;
        }
        if end > 0 {
            let note = Paragraph::new(t("scroll for more")).dim();
            f.render_widget(note, button(from, t("scroll for more")));
        }
    }

    /// The limits are enforced when drawing.
    fn select(&mut self, i: usize) {
        self.selected = i;
        self.follow = true;
    }

    pub fn on_key(&mut self, k: &KeyEvent) -> Outcome {
        match k.code {
            KeyCode::Esc | KeyCode::F(6) => return Outcome::Close,
            KeyCode::Enter => return Outcome::Open(self.selected),
            KeyCode::Char('a' | 'A') if !self.all.is_empty() => return Outcome::ApproveAll,
            KeyCode::Up => self.select(self.selected.saturating_sub(1)),
            KeyCode::Down => self.select(self.selected + 1),
            KeyCode::PageUp => self.first = self.first.saturating_sub(self.room),
            KeyCode::PageDown => self.first += self.room,
            _ => {}
        }
        Outcome::Stay
    }

    pub fn on_mouse(&mut self, m: &MouseEvent) -> Outcome {
        let pos = Position::new(m.column, m.row);
        match m.kind {
            MouseEventKind::ScrollUp => self.first = self.first.saturating_sub(1),
            MouseEventKind::ScrollDown => self.first += 1,
            MouseEventKind::Down(_) if self.close.contains(pos) => return Outcome::Close,
            MouseEventKind::Down(_) if self.open.contains(pos) => {
                return Outcome::Open(self.selected);
            }
            MouseEventKind::Down(_) if self.all.contains(pos) => return Outcome::ApproveAll,
            MouseEventKind::Down(_) => {
                let hit = self.hits.iter().find(|(_, r)| r.contains(pos));
                return hit.map_or(Outcome::Stay, |(i, _)| Outcome::Open(*i));
            }
            _ => {}
        }
        Outcome::Stay
    }
}

fn line(entry: &Entry, on: bool, (kind, name): (usize, usize), width: usize) -> Line<'static> {
    let style = match on {
        true => Style::new().bold().reversed(),
        false => Style::new().bold(),
    };
    let color = match entry.kind {
        "question" => Color::LightMagenta,
        "notice" => Color::LightRed,
        _ => Color::LightYellow,
    };
    let title = format!(" {:<name$} ", clip(&entry.name, name));
    let room = width.saturating_sub(kind + title.chars().count() + entry.time.len() + 4);
    let detail = clip(&entry.detail.replace('\t', " "), room);
    Line::from(vec![
        Span::styled(format!("{:<kind$} ", t(entry.kind)), color),
        Span::styled(title, style),
        Span::raw(format!(" {detail:<room$}  ")),
        Span::raw(entry.time.clone()).dim(),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    #[test]
    fn many_items_scroll() {
        let entry = |n: usize| Entry {
            kind: "question",
            name: format!("session-{n}"),
            time: "1m ago".into(),
            detail: "long ".repeat(30),
        };
        let entries: Vec<_> = (0..30).map(entry).collect();
        let mut term = Terminal::new(TestBackend::new(80, 20)).unwrap();
        let mut list = List::default();
        let mut screen = |list: &mut List| {
            term.draw(|f| list.draw(f, &entries, true, false)).unwrap();
            term.backend().to_string()
        };
        let text = screen(&mut list);
        assert!(text.contains("session-0 ") && !text.contains("session-29"));
        assert!(text.contains("[A APPROVE ALL]"));
        assert!(text.contains("scroll for more") && text.contains("…  1m ago"));
        // The keyboard selection is always visible, and does not go past the end.
        (0..40).for_each(|_| {
            list.on_key(&KeyCode::Down.into());
            screen(&mut list);
        });
        assert!(screen(&mut list).contains("session-29"));
        assert_eq!(list.on_key(&KeyCode::Enter.into()), Outcome::Open(29));
    }
}
