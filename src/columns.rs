//! Left column (sessions and old leaders) and right column (session details).

use std::path::Path;

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

use crate::session::Session;
use crate::store::Leader;
use crate::text::{ago, clip, now, short_path};

/// The lines that connect a worker to its leader.
#[derive(Clone, Copy, Debug, Default)]
pub struct Branch {
    /// A worker below its leader.
    pub child: bool,
    /// Another worker of the same leader follows.
    pub more: bool,
}

/// Height of one session and one old leader.
const SESSION: u16 = 3;
const OLD: u16 = 2;
/// Button at the right end of the second line.
const CLOSE: &str = "[CLOSE]";
const DELETE: &str = "[DEL]";
/// Distance from a button to the border.
const GAP: u16 = 1;

#[derive(Debug, PartialEq)]
pub enum Click {
    Session(usize),
    /// Close button of a session.
    Close(usize),
    Resume(usize),
    Delete(usize),
}

/// First line of the old leaders list. The title is only written if there are sessions above.
fn old_top(left: Rect, sessions: usize) -> u16 {
    left.y + 1 + sessions as u16 * SESSION + u16::from(sessions > 0)
}

/// Lines left below the session list.
pub fn room(left: Rect, sessions: usize) -> u16 {
    left.height.saturating_sub(1 + sessions as u16 * SESSION)
}

/// Number of old leaders that fit in the left column.
pub fn old_rows(left: Rect, sessions: usize) -> usize {
    let room = left.bottom().saturating_sub(old_top(left, sessions));
    usize::from(room / OLD)
}

/// `first`: the first visible old leader.
pub fn click(
    left: Rect,
    pos: Position,
    sessions: usize,
    old: usize,
    first: usize,
) -> Option<Click> {
    let top = left.y + 1;
    if !left.contains(pos) || pos.y < top {
        return None;
    }
    let on = |button: &str| pos.x + 1 + GAP + button.len() as u16 >= left.right();
    let row = pos.y - top;
    let index = usize::from(row / SESSION);
    if index < sessions {
        let hit = on(CLOSE) && row % SESSION == 1;
        return Some(if hit {
            Click::Close(index)
        } else {
            Click::Session(index)
        });
    }
    let row = pos.y.checked_sub(old_top(left, sessions))?;
    let line = usize::from(row / OLD);
    let index = first + line;
    if index >= old || line >= old_rows(left, sessions) {
        return None;
    }
    let hit = on(DELETE) && row % OLD == 1;
    Some(if hit {
        Click::Delete(index)
    } else {
        Click::Resume(index)
    })
}

pub fn status(s: &Session) -> (Color, String) {
    // Copy first: `busy` locks `info` again.
    let exit = s.info().exit;
    label(exit, s.attention, s.checking, s.busy())
}

/// "Needs an answer" comes first, because Claude's permission dialog keeps blinking,
/// which makes the session look busy.
fn label(exit: Option<u32>, attention: bool, checking: bool, busy: bool) -> (Color, String) {
    match exit {
        Some(code) => (Color::Red, format!("stopped ({code})")),
        None if attention => (Color::Magenta, "needs answer".to_string()),
        None if checking => (Color::Cyan, "checking".to_string()),
        None if busy => (Color::Green, "active".to_string()),
        None => (Color::Yellow, "waiting".to_string()),
    }
}

pub fn left(
    f: &mut Frame,
    area: Rect,
    sessions: &[Session],
    branches: &[Branch],
    active: usize,
    old: &[Leader],
    first: usize,
) {
    if area.is_empty() {
        return;
    }
    let title = if sessions.is_empty() {
        " PAST LEADERS "
    } else {
        " SESSIONS "
    };
    let block = Block::new()
        .borders(Borders::RIGHT | Borders::TOP)
        .title(title);
    f.render_widget(block, area);

    // Border 1, dot 3, and a space on both sides of the name.
    let width = usize::from(area.width.saturating_sub(6));
    let row = |f: &mut Frame, y: u16, line: Line| {
        let row = Rect::new(area.x, y, area.width.saturating_sub(1), 1);
        f.render_widget(Paragraph::new(line), row.intersection(area));
    };
    // Second line. When narrow, the description is cut, not the button.
    let detail = |f: &mut Frame, y: u16, start: &str, text: &str, button: Option<Span>| {
        let size = button.as_ref().map_or(0, |b| b.width() as u16);
        let used = 1 + start.chars().count() as u16 + if size > 0 { size + GAP + 1 } else { 0 };
        let text = clip(text, usize::from(area.width.saturating_sub(used)));
        row(f, y, Line::from(format!("{start}{text}")).dim());
        if let Some(button) = button {
            let x = area.right().saturating_sub(1 + GAP + size);
            let place = Rect::new(x, y, size, 1).intersection(area);
            f.render_widget(Paragraph::new(button), place);
        }
    };
    for (i, s) in sessions.iter().enumerate() {
        let y = area.y + 1 + i as u16 * SESSION;
        let (color, status) = status(s);
        let mut name = Style::new();
        if i == active {
            name = name.bold().reversed();
        }
        let branch = branches.get(i).copied().unwrap_or_default();
        let (first, second, gap) = match (branch.child, branch.more) {
            (true, true) => (" ├─", " │     ", " │"),
            (true, false) => (" └─", "       ", ""),
            (false, true) => ("", " │  ", " │"),
            (false, false) => ("", "    ", ""),
        };
        let width = width.saturating_sub(first.chars().count());
        let dot = Span::styled(" ● ", color);
        let name = Span::styled(format!(" {} ", clip(&s.name, width)), name);
        row(f, y, Line::from(vec![Span::raw(first).dim(), dot, name]));
        row(f, y + 2, Line::from(gap).dim());
        let title = s.info().title.clone();
        detail(
            f,
            y + 1,
            second,
            &format!("{status} · {title}"),
            Some(Span::raw(CLOSE)),
        );
    }
    let top = old_top(area, sessions.len());
    if old.is_empty() {
        if sessions.is_empty() {
            row(f, top, Line::from(" None yet.").dim());
        }
        return;
    }
    if !sessions.is_empty() {
        row(f, top - 1, Line::from(" PAST LEADERS").dim());
    }
    let shown = old.iter().skip(first).take(old_rows(area, sessions.len()));
    for (i, l) in shown.enumerate() {
        let y = top + i as u16 * OLD;
        let dot = Span::styled(" ○ ", Color::DarkGray);
        row(
            f,
            y,
            Line::from(vec![dot, Span::raw(format!(" {}", clip(&l.name, width)))]),
        );
        let time = ago(now().saturating_sub(l.opened_at));
        let button = Span::styled(DELETE, Color::LightRed);
        detail(
            f,
            y + 1,
            "    ",
            &format!("{} · {time}", l.account),
            Some(button),
        );
    }
}

/// Details of the open session.
pub fn right(f: &mut Frame, area: Rect, s: &Session, home: &Path) {
    if area.is_empty() {
        return;
    }
    let (color, status) = status(s);
    let title = s.info().title.clone();
    let lines = vec![
        Line::from(s.name.clone()).bold(),
        Line::from(Span::styled(status, color)),
        Line::from(title),
        Line::default(),
        Line::from("Folder").dim(),
        Line::from(short_path(&s.cwd, home, usize::MAX)),
    ];
    let block = Block::new()
        .borders(Borders::LEFT | Borders::TOP)
        .title(" DETAILS ");
    let text = Paragraph::new(lines).block(block).wrap(Wrap { trim: true });
    f.render_widget(text, area);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn question_wins_over_blinking_screen() {
        assert_eq!(label(None, true, true, true).1, "needs answer");
        assert_eq!(label(None, false, true, true).1, "checking");
        assert_eq!(label(None, false, false, true).1, "active");
        assert_eq!(label(Some(1), true, true, true).1, "stopped (1)");
    }

    #[test]
    fn clicks_in_left_column() {
        let left = Rect::new(0, 0, 28, 13);
        let at = |x, y, sessions, first| click(left, Position::new(x, y), sessions, 9, first);
        assert_eq!(at(3, 0, 2, 0), None);
        assert_eq!(at(3, 2, 2, 0), Some(Click::Session(0)));
        assert_eq!(at(3, 4, 2, 0), Some(Click::Session(1)));
        assert_eq!(at(25, 5, 2, 0), Some(Click::Close(1)));
        assert_eq!(at(25, 4, 2, 0), Some(Click::Session(1)));
        // The "OLD LEADERS" title, then two lines per leader.
        assert_eq!(at(3, 7, 2, 0), None);
        assert_eq!(at(3, 9, 2, 0), Some(Click::Resume(0)));
        assert_eq!(at(21, 11, 2, 3), Some(Click::Delete(4)));
        assert_eq!(at(20, 11, 2, 3), Some(Click::Resume(4)));
        assert_eq!(at(3, 12, 2, 0), None);
        // Without sessions, the list starts on the first line.
        assert_eq!(at(3, 1, 0, 0), Some(Click::Resume(0)));
        assert_eq!(at(50, 1, 0, 0), None);
    }
}
