//! One row of tabs in the center column, with its buttons at the right end.

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::language::{en, t};
use crate::text::clip;

const NAME: usize = 24;
const MORE: &str = "…";
const ADD: &str = "[+]";
const CHOICES: [(Click, &str); 3] = [
    (Click::NewFile, en("[NEW FILE]")),
    (Click::Terminal, en("[TERMINAL]")),
    (Click::History, en("[GIT TREE]")),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Button {
    /// Open the panel with Claude's plan.
    Plan,
    Split,
    Unsplit,
    Up,
    Down,
}

impl Button {
    fn label(self) -> &'static str {
        match self {
            Self::Plan => t("[SHOW PLAN]"),
            Self::Split => t("[SPLIT]"),
            Self::Unsplit => t("[UNSPLIT]"),
            Self::Up => t("[UP]"),
            Self::Down => t("[DOWN]"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Click {
    Tab(usize),
    Close(usize),
    /// Show the new tab choices.
    Add,
    NewFile,
    Terminal,
    History,
    Button(Button),
}

#[derive(Default)]
pub struct Hits(Vec<(Click, Rect)>);

impl Hits {
    pub fn at(&self, pos: Position) -> Option<Click> {
        let hit = self.0.iter().find(|(_, area)| area.contains(pos));
        hit.map(|(click, _)| *click)
    }
}

pub struct Row<'a> {
    /// Tab names, and whether they can be closed.
    pub tabs: &'a [(String, bool)],
    pub active: usize,
    /// This row has the typing focus.
    pub focused: bool,
    pub buttons: &'a [Button],
    /// The line that divides it from the row above.
    pub line: bool,
    /// The new tab choices are shown, in place of the buttons on the right.
    pub adding: bool,
}

/// First tab and number of visible tabs. The open one is always visible.
fn window(sizes: &[u16], active: usize, room: u16) -> (usize, usize) {
    let fits = |from: usize, to: usize| {
        let edges = u16::from(from > 0) * 2 + u16::from(to < sizes.len()) * 2;
        sizes[from..to].iter().map(|s| s + 1).sum::<u16>() + edges <= room
    };
    let active = active.min(sizes.len().saturating_sub(1));
    let first = (0..active).find(|from| fits(*from, active + 1));
    let first = first.unwrap_or(active);
    let more = (first + 1..=sizes.len()).rev().find(|to| fits(first, *to));
    (first, more.unwrap_or(first + 1).min(sizes.len()) - first)
}

pub fn draw(f: &mut Frame, area: Rect, row: &Row) -> Hits {
    let mut hits = Hits::default();
    if area.is_empty() {
        return hits;
    }
    if row.line {
        f.render_widget(Block::new().borders(Borders::TOP), area);
    }
    let buttons = if row.adding { &[] } else { row.buttons };
    let total: usize = buttons.iter().map(|b| b.label().len() + 1).sum();
    let mut extra = vec![(Click::Add, ADD)];
    if row.adding {
        extra.extend(CHOICES.map(|(click, text)| (click, t(text))));
    }
    let reserved: usize = extra.iter().map(|(_, t)| t.len() + 1).sum();
    let names = row.tabs.iter().map(|(name, close)| {
        let name = clip(name, NAME);
        if *close {
            format!("[{name} x]")
        } else {
            format!("[{name}]")
        }
    });
    let names: Vec<_> = names.collect();
    let size = |text: &str| Span::raw(text).width() as u16;
    let sizes: Vec<_> = names.iter().map(|n| size(n)).collect();
    let room = area.width.saturating_sub((total + reserved) as u16);
    let (first, count) = match sizes.get(row.active) {
        // The new tab choices matter more than the tab names.
        Some(size) if row.adding && room <= *size => (0, 0),
        _ => window(&sizes, row.active, room),
    };
    let mut x = area.x;
    let mut put = |f: &mut Frame, line: Line| {
        let place = Rect::new(x, area.y, line.width() as u16, 1).intersection(area);
        x += line.width() as u16 + 1;
        f.render_widget(Paragraph::new(line), place);
        place
    };
    // Clicking this mark opens the next tab that is not visible yet.
    if first > 0 {
        let place = put(f, Line::from(MORE).dim());
        hits.0.push((Click::Tab(first - 1), place));
    }
    for i in first..first + count {
        let style = match (i == row.active, row.focused) {
            (true, true) => Style::new().fg(Color::LightCyan).bold(),
            (true, false) => Style::new().bold().underlined(),
            _ => Style::new().dim(),
        };
        let place = put(f, Line::styled(names[i].clone(), style));
        if row.tabs[i].1 {
            let close = Rect {
                x: place.right().saturating_sub(2),
                width: 2,
                ..place
            };
            hits.0.push((Click::Close(i), close.intersection(place)));
        }
        hits.0.push((Click::Tab(i), place));
    }
    if first + count < names.len() {
        let place = put(f, Line::from(MORE).dim());
        hits.0.push((Click::Tab(first + count), place));
    }
    for (click, text) in extra {
        let lit = match row.adding {
            true => Style::new().fg(Color::LightCyan).bold(),
            false => Style::new(),
        };
        let place = put(f, Line::styled(text, lit));
        hits.0.push((click, place));
    }
    let mut x = area.right().saturating_sub(total as u16).max(x);
    for button in buttons {
        let label = button.label();
        let place = Rect::new(x, area.y, label.len() as u16, 1).intersection(area);
        x += label.len() as u16 + 1;
        let style = match button {
            Button::Plan => Style::new().fg(Color::LightGreen).bold(),
            _ => Style::new(),
        };
        f.render_widget(Paragraph::new(label).style(style), place);
        hits.0.push((Click::Button(*button), place));
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_tab_is_always_visible() {
        assert_eq!(window(&[10, 10, 10], 0, 40), (0, 3));
        assert_eq!(window(&[10, 10, 10], 0, 30), (0, 2));
        assert_eq!(window(&[10, 10, 10], 2, 30), (1, 2));
        assert_eq!(window(&[10, 10, 10], 1, 15), (1, 1));
        assert_eq!(window(&[10, 10, 10], 2, 3), (2, 1));
        assert_eq!(window(&[], 0, 30), (0, 0));
    }
}
