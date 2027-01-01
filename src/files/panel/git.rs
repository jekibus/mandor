//! Git buttons in the `[GIT]` tab, only for the user.

use std::collections::HashSet;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::widgets::Paragraph;

use super::{Click, Hits};
use crate::files::Status;
use crate::language::t;

pub struct Buttons<'a> {
    /// Checked files.
    pub picked: &'a HashSet<String>,
    /// Result of the last command.
    pub note: Option<&'a str>,
    /// The running command.
    pub busy: Option<&'static str>,
}

/// Draw buttons side by side. Returns the space left after them.
pub fn put(f: &mut Frame, row: Rect, hits: &mut Hits, all: Vec<(Click, &str)>) -> Rect {
    let mut x = row.x;
    for (click, text) in all {
        let place = Rect::new(x, row.y, text.len() as u16, 1);
        // Cut off by the edge of the column.
        let place = place.intersection(Rect {
            x: 0,
            width: row.right(),
            ..row
        });
        x += text.len() as u16 + 1;
        f.render_widget(Paragraph::new(text), place);
        hits.0.push((click, place));
    }
    let x = x.min(row.right());
    Rect::new(x, row.y, row.right() - x, 1)
}

impl Buttons<'_> {
    pub fn top(&self, f: &mut Frame, row: Rect, hits: &mut Hits) {
        if let Some(text) = self.busy {
            f.render_widget(Paragraph::new(text).light_yellow(), row);
            let used = (text.len() as u16 + 1).min(row.width);
            let rest = Rect::new(row.x + used, row.y, row.width - used, 1);
            put(f, rest, hits, vec![(Click::Stop, t("[STOP]"))]);
            return;
        }
        let all = vec![
            (Click::Pull, t("[PULL]")),
            (Click::Push, t("[PUSH]")),
            (Click::Fetch, t("[FETCH]")),
        ];
        put(f, row, hits, all);
    }

    pub fn bottom(&self, f: &mut Frame, row: Rect, hits: &mut Hits, status: &Status) {
        if status.changes.is_empty() && status.doing.is_none() || self.busy.is_some() {
            return;
        }
        let all = status.changes.iter().all(|c| self.picked.contains(&c.path));
        let all = vec![
            (Click::PickAll, if all { t("[NONE]") } else { t("[ALL]") }),
            (Click::Commit, t("[COMMIT]")),
            (Click::Discard, t("[DISCARD]")),
        ];
        put(f, row, hits, all);
    }
}
