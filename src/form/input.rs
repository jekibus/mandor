//! Keyboard, mouse, and pasting in the form.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use super::{Form, Item, Outcome};

impl Form {
    pub fn paste(&mut self, text: &str) {
        if let Some(b) = &mut self.browser {
            b.paste(text);
        } else if self.focus == Item::Name {
            self.typed.extend(text.chars().filter(|c| !c.is_control()));
        }
    }

    pub fn on_key(&mut self, k: &KeyEvent) -> Outcome {
        if let Some(b) = &mut self.browser {
            let outcome = b.on_key(k);
            return self.browsed(outcome);
        }
        match k.code {
            KeyCode::Esc if self.home_screen => {}
            KeyCode::Esc => return Outcome::Close,
            KeyCode::Char(c) if self.focus == Item::Name => {
                if (k.modifiers - KeyModifiers::SHIFT).is_empty() {
                    self.typed.push(c);
                }
            }
            KeyCode::Backspace if self.focus == Item::Name => drop(self.typed.pop()),
            KeyCode::Enter if self.focus == Item::Name => self.focus = Item::Start,
            KeyCode::Enter | KeyCode::Char(' ') => return self.activate(self.focus),
            KeyCode::Tab | KeyCode::Right => self.step(1),
            KeyCode::BackTab | KeyCode::Left => self.step(self.items.len().saturating_sub(1)),
            KeyCode::Up => self.vertical(false),
            KeyCode::Down => self.vertical(true),
            _ => {}
        }
        Outcome::Stay
    }

    fn step(&mut self, by: usize) {
        let at = self.items.iter().position(|(i, _)| *i == self.focus);
        if !self.items.is_empty() {
            self.focus = self.items[(at.unwrap_or(0) + by) % self.items.len()].0;
        }
    }

    /// Move to the nearest line above or below.
    fn vertical(&mut self, down: bool) {
        let Some((_, from)) = self.items.iter().find(|(i, _)| *i == self.focus) else {
            return;
        };
        let last = self.first + self.shown;
        match self.focus {
            Item::Project(i) if down && i + 1 == last && last < self.choices.projects.len() => {
                self.first += 1;
                self.focus = Item::Project(i + 1);
                return;
            }
            Item::Project(i) if !down && i == self.first && i > 0 => {
                self.first -= 1;
                self.focus = Item::Project(i - 1);
                return;
            }
            _ => {}
        }
        let ahead = self
            .items
            .iter()
            .filter(|(_, r)| if down { r.y > from.y } else { r.y < from.y });
        let near = ahead.min_by_key(|(_, r)| (r.y.abs_diff(from.y), r.x.abs_diff(from.x)));
        self.focus = near.map_or(self.focus, |(item, _)| *item);
    }

    pub fn on_mouse(&mut self, m: &MouseEvent) -> Outcome {
        if let Some(b) = &mut self.browser {
            let outcome = b.on_mouse(m);
            return self.browsed(outcome);
        }
        let pos = Position::new(m.column, m.row);
        match m.kind {
            MouseEventKind::Down(_) => {
                let hit = self.items.iter().find(|(_, r)| r.contains(pos));
                hit.map(|(i, _)| *i)
                    .map_or(Outcome::Stay, |i| self.activate(i))
            }
            MouseEventKind::ScrollUp => {
                self.first = self.first.saturating_sub(1);
                Outcome::Stay
            }
            MouseEventKind::ScrollDown => {
                self.first += 1;
                Outcome::Stay
            }
            _ => Outcome::Stay,
        }
    }
}
