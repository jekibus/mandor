//! Drawing the popup for a new PR.

use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph};

use super::{Field, Found, PullPopup, Stage};
use crate::github::Compare;
use crate::text::clip;
use crate::view;

const WIDTH: u16 = 76;
const HEIGHT: u16 = 18;
/// Width of the names in front of the fields.
const NAMES: u16 = 7;
/// Rows that are not for the text of the PR.
const FIXED: u16 = 9;

impl PullPopup {
    /// The summary below the branches, at most two lines.
    fn summary(&self) -> Vec<(String, Style)> {
        let warn = Style::new().fg(Color::LightYellow);
        let compare = match &self.found {
            Found::Checking => return vec![("Comparing...".into(), Style::new().dim())],
            Found::No(why) => return vec![(why.clone(), Style::new().fg(Color::LightRed))],
            Found::Ready(compare) => compare,
        };
        let many = |n: usize, what: &str| match n {
            1 => format!("1 {what}"),
            n => format!("{n} {what}s"),
        };
        let mut first = format!(
            "{}, {}.",
            many(compare.commits, "commit"),
            many(compare.files, "file")
        );
        let style = match &compare.conflicts {
            None => Style::new(),
            Some(files) if files.is_empty() => {
                first += " No conflicts.";
                Style::new().fg(Color::LightGreen)
            }
            Some(files) => {
                first += &format!(" CONFLICTS: {}", files.join(", "));
                warn
            }
        };
        let push = compare.push.map(|n| match n {
            0 => "The branch is not on GitHub yet and will be pushed.".to_string(),
            n => format!("{} not on GitHub yet, will be pushed.", many(n, "commit")),
        });
        let push = push.map(|text| (text, warn));
        [(first, style)].into_iter().chain(push).collect()
    }

    pub fn draw(&mut self, f: &mut Frame) {
        self.fields.clear();
        (self.create, self.close) = (Rect::ZERO, Rect::ZERO);
        let project = self.project.file_name().unwrap_or_default();
        let name = format!(" New PR · {} ", clip(&project.to_string_lossy(), 40));
        let note = match &self.stage {
            Stage::Form => None,
            Stage::Loading => Some((name.as_str(), "Getting the branches...")),
            Stage::Sending => Some((name.as_str(), "Creating the PR...")),
            Stage::Done(title, text) => Some((*title, text.as_str())),
        };
        if let Some((title, text)) = note {
            self.close = view::confirm(f, title, text, "").no;
            return;
        }
        let size = (Constraint::Length(WIDTH), Constraint::Length(HEIGHT));
        let area = f.area().centered(size.0, size.1);
        f.render_widget(Clear, area);
        let block = Block::bordered().title(name);
        let inner = block.inner(area);
        f.render_widget(block, area);
        let width = inner.width.saturating_sub(2);
        let row = |y: u16, height: u16| {
            Rect::new(inner.x + 1, inner.y + y, width, height).intersection(inner)
        };
        let right = |area: Rect| Rect {
            x: area.x + NAMES,
            width: area.width.saturating_sub(NAMES),
            ..area
        };
        let chosen = |on: bool| match on {
            true => Style::new().fg(Color::LightCyan).bold(),
            false => Style::new(),
        };
        let sides = [
            (Field::From, "From", &self.branches.from),
            (Field::To, "To", &self.branches.to),
        ];
        for (y, (field, label, branch)) in sides.into_iter().enumerate() {
            let line = row(y as u16, 1);
            f.render_widget(label, line);
            let text = format!(
                "[{} ▾]",
                clip(branch, usize::from(width).saturating_sub(12))
            );
            let place = right(line);
            let size = (Line::from(text.as_str()).width() as u16).min(place.width);
            let place = Rect {
                width: size,
                ..place
            };
            f.render_widget(
                Paragraph::new(text).style(chosen(self.focus == field)),
                place,
            );
            self.fields.push((field, place));
        }
        for (y, (text, style)) in self.summary().into_iter().enumerate() {
            let text = Paragraph::new(clip(&text, usize::from(width))).style(style);
            f.render_widget(text, row(2 + y as u16, 1));
        }

        let body = inner.height.saturating_sub(FIXED).max(1);
        let places = [
            (Field::Title, "Title", row(5, 2)),
            (Field::Body, "Body", row(7, body)),
        ];
        for (field, label, place) in places {
            let on = self.focus == field;
            f.render_widget(Line::from(label).style(chosen(on)), place);
            let editor = match field {
                Field::Title => &mut self.title,
                _ => &mut self.body,
            };
            editor.draw(f, right(place), on);
            self.fields.push((field, right(place)));
        }

        let mark = if self.draft { "[x] DRAFT" } else { "[ ] DRAFT" };
        let place = Rect {
            width: mark.len() as u16,
            ..row(7 + body, 1)
        };
        let style = chosen(self.focus == Field::Draft);
        f.render_widget(Paragraph::new(mark).style(style), place);
        self.fields.push((Field::Draft, place));

        let create = match &self.found {
            Found::Ready(Compare { push: Some(_), .. }) => "[^S PUSH + CREATE]",
            _ => "[^S CREATE]",
        };
        let button = |x: u16, text: &str| Rect {
            x,
            width: text.len() as u16,
            ..row(8 + body, 1)
        };
        self.create = button(inner.x + 1, create).intersection(inner);
        self.close = button(self.create.right() + 2, "[ESC CANCEL]").intersection(inner);
        let style = match self.ready() {
            Some(_) => Style::new().green().bold(),
            None => Style::new().dim(),
        };
        f.render_widget(Paragraph::new(create).style(style), self.create);
        f.render_widget("[ESC CANCEL]", self.close);
    }
}
