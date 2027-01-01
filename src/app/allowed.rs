//! Accounts that the workers of an open leader may use, with `[ACCOUNTS]` in `[DETAILS]`.

use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Block, Clear, Paragraph};

use super::details::name;
use super::{App, Popup};
use crate::language::{self, t};
use crate::store::Project;
use crate::text::{clip, wrap};

const WIDTH: u16 = 66;
/// Height apart from the projects.
const CHROME: u16 = 8;
const NOTE: &str = "Workers that already use an account keep it. The leader reads the project \
notes of a new account once it is opened again.";

#[derive(Clone, Copy)]
pub enum Choice {
    Save,
    Cancel,
    /// Project and account.
    Mark(usize, usize),
}

pub struct Allowed {
    /// The leader, by the name of its folder.
    leader: String,
    projects: Vec<Project>,
    accounts: Vec<String>,
    /// Project and account under the keyboard.
    focus: (usize, usize),
    /// The first visible project.
    first: usize,
    shown: usize,
    error: String,
    hits: Vec<(Choice, Rect)>,
}

impl Allowed {
    pub fn on_key(&mut self, k: &KeyEvent) -> Option<Choice> {
        let (row, column) = &mut self.focus;
        match k.code {
            KeyCode::Esc => return Some(Choice::Cancel),
            KeyCode::Enter => return Some(Choice::Save),
            KeyCode::Char(' ') => return Some(Choice::Mark(*row, *column)),
            KeyCode::Up => *row = row.saturating_sub(1),
            KeyCode::Down => *row = (*row + 1).min(self.projects.len().saturating_sub(1)),
            KeyCode::Left => *column = column.saturating_sub(1),
            KeyCode::Right => *column = (*column + 1).min(self.accounts.len().saturating_sub(1)),
            _ => return None,
        }
        self.first = self.first.min(self.focus.0);
        self.first = self
            .first
            .max((self.focus.0 + 1).saturating_sub(self.shown));
        None
    }

    pub fn on_mouse(&mut self, m: &MouseEvent) -> Option<Choice> {
        let pos = Position::new(m.column, m.row);
        match m.kind {
            MouseEventKind::ScrollUp => self.first = self.first.saturating_sub(1),
            // The lower limit is enforced when drawing.
            MouseEventKind::ScrollDown => self.first += 1,
            MouseEventKind::Down(_) => {
                let hit = self.hits.iter().find(|(_, area)| area.contains(pos));
                return hit.map(|(choice, _)| *choice);
            }
            _ => {}
        }
        None
    }

    fn mark(&mut self, project: usize, account: usize) {
        self.error.clear();
        self.focus = (project, account);
        let (Some(p), Some(name)) = (self.projects.get_mut(project), self.accounts.get(account))
        else {
            return;
        };
        let chosen = &mut p.worker_accounts;
        match chosen.iter().position(|a| a == name) {
            Some(at) => drop(chosen.remove(at)),
            None => chosen.push(name.clone()),
        }
    }

    pub fn draw(&mut self, f: &mut Frame) {
        let room = f.area().height.saturating_sub(CHROME).max(1);
        self.shown = self.projects.len().min(room.into());
        self.first = self.first.min(self.projects.len() - self.shown);
        let height = Constraint::Length(CHROME + self.shown as u16);
        let area = f.area().centered(Constraint::Length(WIDTH), height);
        f.render_widget(Clear, area);
        let block = Block::bordered().title(t(" Accounts for workers "));
        let inner = block.inner(area);
        f.render_widget(block, area);
        self.hits.clear();

        let x = inner.x + 1;
        let widths = self.accounts.iter().map(|a| a.chars().count().max(3) + 2);
        let widths: Vec<u16> = widths.map(|w| w as u16).collect();
        let table = inner.right().saturating_sub(widths.iter().sum());
        let table = table.max(x + 16);
        let mut at = table;
        for (name, width) in self.accounts.iter().zip(&widths) {
            let place = Rect::new(at, inner.y, *width, 1).intersection(inner);
            f.render_widget(Paragraph::new(name.as_str()).dim(), place);
            at += width;
        }
        let rows = self.projects.iter().enumerate();
        let rows = rows.skip(self.first).take(self.shown);
        for ((i, p), y) in rows.zip(inner.y + 1..) {
            let text = clip(&name(&p.path), usize::from(table - x - 1));
            let place = Rect::new(x, y, table - x, 1).intersection(inner);
            f.render_widget(Paragraph::new(text), place);
            let mut at = table;
            for (a, (name, width)) in self.accounts.iter().zip(&widths).enumerate() {
                let on = p.worker_accounts.contains(name);
                let mut style = Style::new();
                if (i, a) == self.focus {
                    style = style.bold().underlined();
                }
                let place = Rect::new(at, y, 3, 1).intersection(inner);
                let text = if on { "[x]" } else { "[ ]" };
                f.render_widget(Paragraph::new(text).style(style), place);
                self.hits.push((Choice::Mark(i, a), place));
                at += width;
            }
        }
        let y = inner.y + 2 + self.shown as u16;
        let (note, style) = match self.error.as_str() {
            "" => (t(NOTE), Style::new().dim()),
            error => (error, Style::new().fg(Color::LightRed)),
        };
        let lines = wrap(note, usize::from(inner.width.saturating_sub(2)));
        for (text, y) in lines.into_iter().zip(y..y + 2) {
            let place = Rect::new(x, y, inner.width.saturating_sub(2), 1).intersection(inner);
            f.render_widget(Line::styled(text, style), place);
        }
        let (mut x, y) = (x, inner.bottom().saturating_sub(1));
        for (choice, text, style) in [
            (Choice::Cancel, t("[ESC CANCEL]"), Style::new()),
            (Choice::Save, t("[ENTER SAVE]"), Style::new().green().bold()),
        ] {
            let place = Rect::new(x, y, text.len() as u16, 1).intersection(inner);
            x += text.len() as u16 + 2;
            f.render_widget(Paragraph::new(text).style(style), place);
            self.hits.push((choice, place));
        }
    }
}

impl App {
    /// For the leader that is shown now.
    pub(super) fn ask_allowed(&mut self) {
        let session = self.sessions.get(self.active);
        let Some(wanted) = session.and_then(|s| s.leader.clone()) else {
            return;
        };
        let accounts = self.store.accounts();
        let all = self.store.leaders().into_iter();
        let Some(mut leader) = all.into_iter().find(|l| l.name == wanted) else {
            return;
        };
        for p in &mut leader.projects {
            // An account that was removed from this computer can no longer be chosen.
            p.worker_accounts.retain(|a| accounts.contains(a));
        }
        self.popups.push(Popup::Allowed(Box::new(Allowed {
            leader: wanted,
            projects: leader.projects,
            accounts,
            focus: (0, 0),
            first: 0,
            shown: 0,
            error: String::new(),
            hits: Vec::new(),
        })));
    }

    pub(super) fn allowed_answered(&mut self, choice: Option<Choice>) {
        let Some(Popup::Allowed(popup)) = self.popups.last_mut() else {
            return;
        };
        match choice {
            None => {}
            Some(Choice::Cancel) => self.close_popup(),
            Some(Choice::Mark(project, account)) => popup.mark(project, account),
            Some(Choice::Save) => {
                let saved = self
                    .store
                    .set_worker_accounts(&popup.leader, &popup.projects);
                if let Err(e) = saved {
                    popup.error = language::error(&e);
                    return;
                }
                let leader = popup.leader.clone();
                self.close_popup();
                self.keep_to_allowed(&leader);
            }
        }
    }

    /// New workers that wait in the Inbox do not start on an account that was just unchecked.
    fn keep_to_allowed(&mut self, leader: &str) {
        for p in &mut self.inbox {
            if p.worker.leader != leader || !p.starts_worker() {
                continue;
            }
            let allowed = self.store.worker_accounts(leader, &p.worker.project);
            if !allowed.contains(&p.worker.account)
                && let Some(first) = allowed.first()
            {
                p.worker.account = first.clone();
            }
        }
    }
}
