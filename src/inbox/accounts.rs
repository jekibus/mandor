//! The account choice line for a new worker.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

use super::{Choice, InboxPopup, paint};
use crate::app::Accounts;
use crate::language::t;

impl InboxPopup {
    /// Height of the account line and its warning.
    pub(super) const ACCOUNTS: u16 = 2;

    pub(super) fn draw_accounts(
        &mut self,
        f: &mut Frame,
        accounts: &Accounts,
        selected: &str,
        area: Rect,
    ) {
        let line = |y: u16| Rect::new(area.x, area.y + y, area.width, 1).intersection(area);
        let mut x = area.x;
        let mut put = |f: &mut Frame, text: String| {
            let width = Line::from(text.as_str()).width() as u16;
            let rect = Rect {
                x,
                width,
                ..line(0)
            }
            .intersection(area);
            f.render_widget(Paragraph::new(text), rect);
            x += width + 2;
            rect
        };
        put(f, t("Account").into());
        for (name, used) in &accounts.choices {
            let mark = if name == selected { "(•)" } else { "( )" };
            let used = used.map_or(String::new(), |used| format!(" {used}%"));
            let rect = put(f, format!("{mark} {name}{used}"));
            self.buttons.push((Choice::Account(name.clone()), rect));
        }
        self.next = None;
        if accounts.choices.len() > 1 {
            let names: Vec<_> = accounts.choices.iter().map(|(name, _)| name).collect();
            let now = names.iter().position(|n| *n == selected);
            let next = names.get(now.map_or(0, |i| (i + 1) % names.len()));
            if let Some(next) = next {
                let choice = Choice::Account((*next).clone());
                self.next = Some(choice.clone());
                let rect = put(f, t("[A NEXT]").into());
                self.buttons.push((choice, rect));
            }
        }
        if let Some(warning) = &accounts.warning {
            f.render_widget(Paragraph::new(paint(warning)), line(1));
        }
    }
}
