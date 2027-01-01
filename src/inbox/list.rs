//! List of questions and proposals in the left column.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::language::{en, say, t};
use crate::text::clip;

/// The most lines written. The rest is in the dialog.
const ROWS: usize = 5;
const OPEN: &str = "[OPEN]";
/// Tells a new user what this part is for.
const EMPTY: [&str; 2] = [en(" Questions and approvals"), en(" appear here.")];

/// Height of the list with its title, and an empty line below it if there is room.
/// `room` is what is left of the left column after the session list.
pub fn height(count: usize, room: u16) -> u16 {
    match count.min(ROWS) as u16 {
        // Left out if old leaders need the space.
        0 if room < EMPTY.len() as u16 * 5 => 0,
        0 => EMPTY.len() as u16 + 2,
        rows if room >= rows + 2 => rows + 2,
        rows => rows.min(room.saturating_sub(1)).max(1) + 1,
    }
}

fn lines(count: usize, height: u16) -> usize {
    count.min(ROWS).min(usize::from(height.saturating_sub(1)))
}

/// How many can be clicked. If they do not fit, the last line is used for "+2 more".
pub fn rows(count: usize, height: u16) -> usize {
    let lines = lines(count, height);
    lines - usize::from(count > lines && lines > 0)
}

/// `rows`: the type, and the worker or leader name.
pub fn section(f: &mut Frame, area: Rect, inbox: &[(&'static str, String)]) {
    if area.is_empty() {
        return;
    }
    let block = Block::new().borders(Borders::RIGHT | Borders::TOP);
    if inbox.is_empty() {
        f.render_widget(block.title(t(" INBOX ")), area);
        let place = Rect::new(area.x, area.y + 1, area.width - 1, EMPTY.len() as u16);
        let text = EMPTY.map(|text| Line::from(t(text))).to_vec();
        return f.render_widget(Paragraph::new(text).dim(), place.intersection(area));
    }
    let title = Span::styled(
        say!(" INBOX ({}) ", inbox.len()),
        Style::new().fg(Color::LightYellow).bold(),
    );
    f.render_widget(block.title(title), area);
    let size = t(OPEN).len() as u16;
    let button = Rect::new(area.right().saturating_sub(size + 2), area.y, size, 1);
    f.render_widget(Paragraph::new(t(OPEN)), button.intersection(area));

    let rows = lines(inbox.len(), area.height);
    let width = usize::from(area.width.saturating_sub(2));
    for i in 0..rows {
        let (kind, name) = (t(inbox[i].0), &inbox[i].1);
        let last = i + 1 == rows && inbox.len() > rows;
        let line = if last {
            Line::from(say!(" +{} more", inbox.len() - i)).dim()
        } else {
            let room = width.saturating_sub(kind.len() + 2);
            let name = Span::raw(clip(name, room));
            Line::from(vec![Span::raw(format!(" {kind} ")).dim(), name])
        };
        let place = Rect::new(area.x, area.y + 1 + i as u16, area.width - 1, 1);
        f.render_widget(Paragraph::new(line), place.intersection(area));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_a_blank_row_when_there_is_room() {
        assert_eq!((height(0, 20), height(2, 20), height(9, 20)), (4, 4, 7));
        assert_eq!(height(0, 9), 0);
        assert_eq!((height(2, 3), height(2, 1)), (3, 2));
        assert_eq!((rows(2, 4), rows(5, 7), rows(9, 7)), (2, 5, 4));
        assert_eq!((rows(2, 3), rows(2, 2)), (2, 0));
    }
}
