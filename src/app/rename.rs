//! Another name for a leader, with `[RENAME]` in `[DETAILS]`.

use crate::language::{self, say, t};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::widgets::{Block, Clear, Paragraph};

use super::{App, Popup};

const HINT: &str = "Empty: back to its first name. Its folder stays the same.";

#[derive(Clone, Copy)]
pub enum Choice {
    Save,
    Cancel,
}

pub struct Rename {
    /// The leader, by the name of its folder.
    leader: String,
    input: String,
    error: String,
    hits: Vec<(Choice, Rect)>,
}

impl Rename {
    pub fn paste(&mut self, text: &str) {
        let text = text.trim().chars().filter(|c| !c.is_control());
        self.input.extend(text);
    }

    pub fn on_key(&mut self, k: &KeyEvent) -> Option<Choice> {
        match k.code {
            KeyCode::Esc => return Some(Choice::Cancel),
            KeyCode::Enter => return Some(Choice::Save),
            KeyCode::Backspace => drop(self.input.pop()),
            KeyCode::Char('u') if k.modifiers == KeyModifiers::CONTROL => self.input.clear(),
            KeyCode::Char(c) if (k.modifiers - KeyModifiers::SHIFT).is_empty() => {
                self.input.push(c);
            }
            _ => return None,
        }
        self.error.clear();
        None
    }

    pub fn click(&self, pos: Position) -> Option<Choice> {
        let hit = self.hits.iter().find(|(_, area)| area.contains(pos));
        hit.map(|(choice, _)| *choice)
    }

    pub fn draw(&mut self, f: &mut Frame) {
        let area = f
            .area()
            .centered(Constraint::Length(62), Constraint::Length(7));
        f.render_widget(Clear, area);
        let block = Block::bordered().title(t(" Rename session "));
        let inner = block.inner(area);
        f.render_widget(block, area);
        let row = |y: u16| {
            let width = inner.width.saturating_sub(2);
            Rect::new(inner.x + 1, inner.y + y, width, 1).intersection(inner)
        };
        // The end is what the user types, so it stays visible.
        let room = usize::from(row(0).width).saturating_sub(7);
        let skip = self.input.chars().count().saturating_sub(room);
        let shown: String = self.input.chars().skip(skip).collect();
        let field = Paragraph::new(say!("Name: {}█", shown)).style(Color::LightCyan);
        f.render_widget(field, row(0));
        let note = match self.error.as_str() {
            "" => Paragraph::new(t(HINT)).dim(),
            error => Paragraph::new(error).light_red(),
        };
        f.render_widget(note, row(2));
        self.hits.clear();
        let mut x = inner.x + 1;
        for (choice, text, style) in [
            (Choice::Cancel, t("[ESC CANCEL]"), Style::new()),
            (Choice::Save, t("[ENTER SAVE]"), Style::new().green().bold()),
        ] {
            let place = Rect::new(x, inner.y + 4, text.len() as u16, 1).intersection(inner);
            x += text.len() as u16 + 2;
            f.render_widget(Paragraph::new(text).style(style), place);
            self.hits.push((choice, place));
        }
    }
}

impl App {
    /// The leader that is shown now.
    pub(super) fn ask_rename(&mut self) {
        let session = self.sessions.get(self.active);
        let Some(leader) = session.and_then(|s| s.leader.clone()) else {
            return;
        };
        self.popups.push(Popup::Rename(Box::new(Rename {
            input: self.store.leader_title(&leader),
            leader,
            error: String::new(),
            hits: Vec::new(),
        })));
    }

    pub(super) fn renamed(&mut self, choice: Option<Choice>) {
        let Some(Popup::Rename(rename)) = self.popups.last_mut() else {
            return;
        };
        match choice {
            None => {}
            Some(Choice::Cancel) => self.close_popup(),
            Some(Choice::Save) => {
                let leader = rename.leader.clone();
                if let Err(e) = self.store.rename_leader(&leader, &rename.input) {
                    rename.error = language::error(&e);
                    return;
                }
                let title = self.store.leader_title(&leader);
                let account = self.store.leader_account(&leader).unwrap_or_default();
                let mut all = self.sessions.iter_mut();
                if let Some(s) = all.find(|s| s.leader.as_ref() == Some(&leader)) {
                    s.name = format!("{title} {account}");
                }
                self.close_popup();
            }
        }
    }

    /// Proposals show the name their leader has now.
    pub(super) fn name_leaders(&mut self) {
        for p in &mut self.inbox {
            p.leader = self.store.leader_title(&p.worker.leader);
        }
    }
}
