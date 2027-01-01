//! Drawing the new leader popup.

use ratatui::Frame;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph};

use super::{Form, Item};
use crate::language::{say, t};
use crate::limits::Limits;
use crate::text::short_path;

const WIDTH: u16 = 74;
const MIN_WIDTH: u16 = 50;
/// Popup height apart from the project list.
const CHROME: u16 = 16;
const LOGIN: &str = "None yet. In a terminal: CLAUDE_CONFIG_DIR=~/.claude-<name> claude";
const TRUST: &str = "Claude will trust these projects: their settings may run commands.";

impl Form {
    pub fn draw(&mut self, f: &mut Frame, area: Rect, limits: &Limits) {
        // On a narrow screen, cover the left column too so that all columns fit.
        let area = if area.width < MIN_WIDTH {
            f.area()
        } else {
            area
        };
        let room = area.height.saturating_sub(CHROME + 1).max(1);
        let count = self.choices.projects.len();
        self.shown = count.min(room.into());
        self.first = self.first.min(count - self.shown);
        let height = match self.browser {
            Some(_) => 20,
            None => CHROME + self.shown.max(1) as u16,
        };
        let popup = area.centered(Constraint::Length(WIDTH), Constraint::Length(height));
        self.area = popup;
        if let Some(b) = &mut self.browser {
            return b.draw(f, popup);
        }
        f.render_widget(Clear, popup);
        let block = Block::bordered().title(t(" New leader "));
        let inner = block.inner(popup);
        f.render_widget(block, popup);
        self.items.clear();

        let (x, mut y) = (inner.x + 1, inner.y);
        let label = |f: &mut Frame, x: u16, y: u16, text: &str| {
            // Only as wide as its text, so that the button beside it is not dimmed.
            let area = Rect::new(x, y, cells(text), 1).intersection(inner);
            f.render_widget(Paragraph::new(text).dim(), area);
        };
        label(f, x, y, t("Name"));
        let name = self.name();
        let field = Rect::new(x + 6, y, inner.width.saturating_sub(8), 1).intersection(inner);
        // The automatic name is dimmed, until the user changes it.
        let mut style = Style::new().underlined();
        if self.typed.is_empty() {
            style = style.dim();
        }
        f.render_widget(Paragraph::new(name.as_str()).style(style), field);
        self.items
            .push((Item::Name, Rect::new(x, y, 6, 1).union(field)));
        if self.focus == Item::Name {
            let width = cells(&self.typed);
            f.set_cursor_position((field.x + width.min(field.width), y));
        }
        y += 2;
        label(f, x, y, t("Leader account, limit used"));
        y += 1;
        if self.accounts.is_empty() {
            label(f, x, y, t(LOGIN));
        }
        let mut at = x;
        for (i, (name, used)) in limits.choices(&self.accounts).iter().enumerate() {
            let used = used.map_or(String::new(), |used| format!(" {used}%"));
            let mark = if *name == self.choices.leader_account {
                "•"
            } else {
                " "
            };
            at = self.item(
                f,
                inner,
                at,
                y,
                Item::Account(i),
                &format!("({mark}) {name}{used}"),
            ) + 2;
        }
        y += 2;
        // Account columns are as wide as their name, so that titles and checkboxes line up.
        let widths: Vec<u16> = self.accounts.iter().map(|a| cells(a).max(3) + 2).collect();
        let remove = inner.right().saturating_sub(8);
        let table = remove.saturating_sub(widths.iter().sum()).max(x + 16);
        label(f, x, y, t("Projects"));
        label(f, table, y, t("Worker accounts"));
        y += 1;
        let mut at = table;
        for (name, width) in self.accounts.iter().zip(&widths) {
            label(f, at, y, name);
            at += width;
        }
        y += 1;
        if count == 0 {
            label(f, x, y, t("None yet. Add a folder below."));
            y += 1;
        }
        for i in self.first..self.first + self.shown {
            let p = self.choices.projects[i].clone();
            let path = short_path(
                &p.path,
                &self.home,
                usize::from(table - x).saturating_sub(5),
            );
            let text = format!("[{}] {path}", mark(p.enabled));
            self.item(f, inner, x, y, Item::Project(i), &text);
            let mut at = table;
            for (a, width) in widths.iter().enumerate() {
                let on = p.worker_accounts.contains(&self.accounts[a]);
                let text = format!("[{}]", mark(on));
                self.item(f, inner, at, y, Item::Worker(i, a), &text);
                at += width;
            }
            self.item(f, inner, remove, y, Item::Remove(i), t("[DEL]"));
            y += 1;
        }
        y += 1;
        self.item(f, inner, x, y, Item::Add, t("[ADD]"));
        if self.shown < count {
            label(
                f,
                x + 20,
                y,
                &say!("{} of {}, scroll for more", self.shown, count),
            );
        }
        y += 2;
        label(f, x, y, t("Max workers at once"));
        let end = self.item(f, inner, x + 24, y, Item::Less, "[-]");
        label(f, end + 1, y, &self.choices.max_workers.to_string());
        self.item(f, inner, end + 3, y, Item::More, "[+]");
        y += 2;
        let error = Rect::new(x, y, inner.width.saturating_sub(1), 1).intersection(inner);
        if self.error.is_empty() {
            label(f, x, y, t(TRUST));
        }
        f.render_widget(Paragraph::new(self.error.as_str()).fg(Color::Red), error);
        y += 1;
        let mut at = x;
        if !self.home_screen {
            at = self.item(f, inner, x, y, Item::Cancel, t("[CANCEL]")) + 2;
        }
        at = self.item(f, inner, at, y, Item::Start, t("[NEW]")) + 2;
        at = self.item(f, inner, at, y, Item::Terminal, t("[TERMINAL]")) + 2;
        self.item(f, inner, at, y, Item::Language, t(self.language.button()));
    }

    /// Draw one part and record its position. Returns the column after it.
    fn item(&mut self, f: &mut Frame, inner: Rect, x: u16, y: u16, item: Item, text: &str) -> u16 {
        let width = text.chars().count() as u16;
        let area = Rect::new(x, y, width, 1).intersection(inner);
        let mut style = match item {
            Item::Start => Style::new().fg(Color::LightGreen).bold(),
            Item::Remove(_) => Style::new().fg(Color::LightRed),
            _ => Style::new(),
        };
        if item == self.focus {
            // Without a background colour, like the other buttons.
            style = style.bold().underlined();
        }
        if !area.is_empty() {
            f.render_widget(Paragraph::new(text).style(style), area);
            self.items.push((item, area));
        }
        x + width
    }
}

fn mark(on: bool) -> char {
    if on { 'x' } else { ' ' }
}

fn cells(text: &str) -> u16 {
    Line::from(text).width() as u16
}
