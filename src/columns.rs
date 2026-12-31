//! Left column: sessions and old leaders.

mod status;

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

pub use self::status::{Status, spinner};
use crate::store::Leader;
use crate::text::{ago, clip, now};

/// The lines that connect a worker to its leader.
#[derive(Clone, Copy, Debug, Default)]
pub struct Branch {
    /// A worker below its leader.
    pub child: bool,
    /// Another worker of the same leader follows.
    pub more: bool,
}

/// What a click on a row is for.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// Session number.
    Session(usize),
    /// A worker without a session, by its ID.
    Stopped(String),
}

pub struct Row {
    pub target: Target,
    pub name: String,
    pub status: Status,
    /// The session being viewed.
    pub active: bool,
    pub branch: Branch,
}

/// Height of one session and one old leader.
const SESSION: u16 = 3;
const OLD: u16 = 2;
/// Button at the right end of the second line.
const CLOSE: &str = "[CLOSE]";
/// As wide as `CLOSE`, so that a click on either is found the same way.
const OPEN: &str = " [OPEN]";
const DELETE: &str = "[DEL]";
/// Distance from a button to the border.
const GAP: u16 = 1;
/// Width in front of the second line.
const INDENT: u16 = 4;

#[derive(Debug, PartialEq)]
pub enum Click {
    /// Row number, and whether its button was clicked.
    Row(usize, bool),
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
        return Some(Click::Row(index, hit));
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

pub fn left(f: &mut Frame, area: Rect, sessions: &[Row], old: &[Leader], first: usize) {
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
    let room = |button: &str| {
        let used = 1 + INDENT + button.len() as u16 + GAP + 1;
        usize::from(area.width.saturating_sub(used))
    };
    let detail = |f: &mut Frame, y: u16, start: &'static str, text: Span, button: Span| {
        let size = button.width() as u16;
        let text = Span::styled(clip(&text.content, room(&button.content)), text.style);
        row(f, y, Line::from(vec![Span::raw(start).dim(), text]));
        let x = area.right().saturating_sub(1 + GAP + size);
        let place = Rect::new(x, y, size, 1).intersection(area);
        f.render_widget(Paragraph::new(button), place);
    };
    for (i, s) in sessions.iter().enumerate() {
        let y = area.y + 1 + i as u16 * SESSION;
        let status = &s.status;
        let mut name = Style::new();
        if s.active {
            name = name.bold().reversed();
        }
        let (first, second, gap) = match (s.branch.child, s.branch.more) {
            (true, true) => (" ├─", " │  ", " │"),
            (true, false) => (" └─", "    ", ""),
            (false, true) => ("", " │  ", " │"),
            (false, false) => ("", "    ", ""),
        };
        let width = width.saturating_sub(first.chars().count());
        let dot = Span::styled(format!(" {} ", status.mark), status.color);
        let name = Span::styled(format!(" {} ", clip(&s.name, width)), name);
        row(f, y, Line::from(vec![Span::raw(first).dim(), dot, name]));
        row(f, y + 2, Line::from(gap).dim());
        let button = match s.target {
            Target::Session(_) => CLOSE,
            Target::Stopped(_) => OPEN,
        };
        let text = Span::styled(status.text(room(button)), status.style());
        detail(f, y + 1, second, text, Span::raw(button));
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
            Span::raw(format!("{} · {time}", l.account)).dim(),
            button,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_in_left_column() {
        let left = Rect::new(0, 0, 28, 13);
        let at = |x, y, sessions, first| click(left, Position::new(x, y), sessions, 9, first);
        assert_eq!(at(3, 0, 2, 0), None);
        assert_eq!(at(3, 2, 2, 0), Some(Click::Row(0, false)));
        assert_eq!(at(3, 4, 2, 0), Some(Click::Row(1, false)));
        assert_eq!(at(25, 5, 2, 0), Some(Click::Row(1, true)));
        assert_eq!(at(25, 4, 2, 0), Some(Click::Row(1, false)));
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
