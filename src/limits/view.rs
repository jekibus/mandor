//! Limits below the left column, and their details in a popup.

use crossterm::event::KeyCode;
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

use super::{FULL, HIGH, Limits, Open, Usage, Window, remaining};
use crate::language::{Language, say, t};
use crate::text::{ago, clip, now};

const INFO: &str = "[INFO]";
const NOTE: &str = "Numbers arrive when an account answers in Mandor. Use outside Mandor shows up \
after that. Cost is Claude Code's estimate, not a bill.";

const LANGUAGE: &str = "LANGUAGE is for the screen, messages on the phone, and answers of Claude \
in sessions opened from now on. AUTO: English, and Claude follows your chat.";

/// Height of the limits part. Zero if the left column is too short.
pub fn height(accounts: usize, room: u16) -> u16 {
    let height = accounts as u16 + 1;
    if accounts > 0 && room >= height + 12 {
        height
    } else {
        0
    }
}

fn percent(w: Option<Window>) -> Span<'static> {
    let Some(used) = w.map(|w| w.percent()) else {
        return Span::raw("  ? ").dim();
    };
    let color = match used {
        FULL.. => Color::Red,
        HIGH.. => Color::Yellow,
        _ => Color::Green,
    };
    Span::styled(format!("{used:>3}%"), color)
}

/// How much of both limits is used.
pub fn numbers(usage: &Usage) -> Vec<Span<'static>> {
    if usage.at == 0 {
        return vec![Span::raw(t("no data yet")).dim()];
    }
    vec![
        Span::raw("5h ").dim(),
        percent(usage.five_hour),
        Span::raw(" 7d ").dim(),
        percent(usage.seven_day),
    ]
}

pub fn section(f: &mut Frame, area: Rect, limits: &Limits) {
    if area.is_empty() {
        return;
    }
    let block = Block::new()
        .borders(Borders::RIGHT | Borders::TOP)
        .title(t(" LIMITS "));
    f.render_widget(block, area);
    let size = t(INFO).len() as u16;
    let button = Rect::new(area.right().saturating_sub(size + 2), area.y, size, 1);
    f.render_widget(Paragraph::new(t(INFO)), button.intersection(area));
    for (i, name) in limits.names.iter().enumerate() {
        let usage = limits.get(name);
        let mut line = vec![Span::raw(format!(" {:<7}", clip(name, 7)))];
        line.extend(numbers(&usage));
        let row = Rect::new(
            area.x,
            area.y + 1 + i as u16,
            area.width.saturating_sub(1),
            1,
        );
        f.render_widget(Paragraph::new(Line::from(line)), row.intersection(area));
    }
}

/// Buttons in the limits popup.
#[derive(Default)]
pub struct Hits {
    pub close: Rect,
    pub language: Rect,
    /// Session number, and its switch account button.
    switches: Vec<(usize, Rect)>,
}

impl Hits {
    pub fn switch_at(&self, pos: Position) -> Option<usize> {
        let mut all = self.switches.iter();
        all.find(|(_, r)| r.contains(pos)).map(|(i, _)| *i)
    }

    /// Number keys, starting from 1.
    pub fn switch_key(&self, key: KeyCode) -> Option<usize> {
        let KeyCode::Char(c) = key else { return None };
        let n = c.to_digit(10)?.checked_sub(1)?;
        self.switches.get(n as usize).map(|(i, _)| *i)
    }
}

pub fn popup(f: &mut Frame, limits: &Limits, sessions: &[Open], language: Language) -> Hits {
    let mut lines = Vec::new();
    for name in &limits.names {
        let usage = limits.get(name);
        let head = Span::styled(format!("{:<10}", clip(name, 9)), Style::new().bold());
        if usage.at == 0 {
            lines.push(Line::from(vec![head, Span::raw(t("no data yet")).dim()]));
            continue;
        }
        let window = |w: Option<Window>| {
            let left = w.map_or(0, |w| w.resets.saturating_sub(now()));
            match left {
                0 => String::new(),
                left => say!("  resets in {}", remaining(left)),
            }
        };
        let time = ago(now().saturating_sub(usage.at));
        lines.push(Line::from(vec![
            head,
            Span::raw("5h "),
            percent(usage.five_hour),
            Span::raw(format!("{:<24}", window(usage.five_hour))),
            Span::raw(say!("updated {}", time)).dim(),
        ]));
        lines.push(Line::from(vec![
            Span::raw(format!("{:<10}7d ", "")),
            percent(usage.seven_day),
            Span::raw(window(usage.seven_day)),
        ]));
    }
    if !sessions.is_empty() {
        lines.extend([
            Line::default(),
            Line::from(t("Estimated cost per open session")).dim(),
        ]);
    }
    let first = lines.len() as u16;
    for (_, name, cost) in sessions {
        let cost = cost.map_or("-".into(), |cost| format!("${cost:.2}"));
        lines.push(Line::from(format!("{cost:<10}{}", clip(name, 40))));
    }
    let rows = lines.len() as u16;
    let size = Constraint::Length(rows + 10);
    let area = f.area().centered(Constraint::Length(68), size);
    f.render_widget(Clear, area);
    let block = Block::bordered().title(t(" Limits "));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let part = |y: u16, height: u16| {
        Rect::new(
            inner.x + 1,
            inner.y + y,
            inner.width.saturating_sub(2),
            height,
        )
        .intersection(inner)
    };
    f.render_widget(Paragraph::new(lines), part(0, rows));
    let mut hits = Hits::default();
    for (n, (session, _, _)) in sessions.iter().enumerate() {
        let label = match n {
            0..9 => say!("[{} SWITCH]", n + 1),
            _ => t("[SWITCH]").into(),
        };
        let row = part(first + n as u16, 1);
        let width = label.len() as u16;
        let x = row.right().saturating_sub(width);
        let button = Rect { x, width, ..row }.intersection(row);
        f.render_widget(Paragraph::new(label), button);
        hits.switches.push((*session, button));
    }
    let note = Paragraph::new(t(NOTE)).wrap(Wrap { trim: true }).dim();
    f.render_widget(note, part(rows + 1, 3));
    let about = Paragraph::new(t(LANGUAGE)).wrap(Wrap { trim: true }).dim();
    f.render_widget(about, part(rows + 4, 3));
    let close = t("[ESC CLOSE]");
    hits.close = Rect {
        y: inner.bottom().saturating_sub(1),
        width: close.len() as u16,
        ..part(0, 1)
    };
    f.render_widget(Paragraph::new(close), hits.close);
    let label = t(language.button());
    hits.language = Rect {
        x: hits.close.right() + 2,
        width: label.len() as u16,
        ..hits.close
    };
    f.render_widget(Paragraph::new(label), hits.language);
    hits
}
