//! Issues a worker is busy with, above the status filter because the filter does not apply to them.

use crate::language::{say, t};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Style, Stylize};
use ratatui::text::Line;

use super::item::draw_item;
use super::{Click, Hits, List};

/// Shown before [MORE] is clicked.
const FEW: usize = 3;
const ROWS: u16 = 3;

/// Returns the height it used, with an empty line below. Nothing if there are no such issues.
pub fn draw(f: &mut Frame, area: Rect, list: &List, hits: &mut Hits) -> u16 {
    let items = list.busy();
    if items.is_empty() || area.height <= ROWS {
        return 0;
    }
    // On a short screen the other issues keep at least half of the height.
    let alone = items.len() == list.items().len();
    let room = match list.all_busy || alone {
        true => area.height - 1,
        false => (area.height / 2).max(ROWS + 1) - 1,
    };
    let few = if list.all_busy { items.len() } else { FEW };
    let shown = few.min(usize::from(room / ROWS)).min(items.len());
    let title = say!("IN PROGRESS {}", items.len());
    let button = match items.len() - shown {
        _ if list.all_busy => Some(t("[LESS]").to_string()),
        0 => None,
        hidden => Some(say!("[MORE {}]", hidden)),
    };
    let top = Rect { height: 1, ..area };
    let size = title.len() as u16 + 1;
    f.render_widget(Line::from(title).dim(), top);
    if let Some(text) = button {
        let x = (top.x + size).min(top.right());
        let place = Rect::new(x, top.y, top.right() - x, 1);
        hits.buttons(f, place, vec![(Click::Busy, text, Style::new())]);
    }
    let mut y = area.y + 1;
    for item in items.into_iter().take(shown) {
        let place = Rect::new(area.x, y, area.width, ROWS).intersection(area);
        draw_item(f, place, item, false, list.marks.get(&item.number));
        hits.0.push((Click::Toggle(item.number), place));
        y += ROWS;
    }
    y + 1 - area.y
}
