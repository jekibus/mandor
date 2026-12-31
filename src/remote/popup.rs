//! The [REMOTE] popup: the address, and buttons to open or lock that computer.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Open,
    Lock,
    Close,
}

#[derive(Default)]
pub struct RemotePopup {
    pub address: String,
    /// What happened last, for example that it is locked.
    pub note: String,
    /// Locking stops everything there, so it is asked twice.
    sure: bool,
    /// Waiting for the other computer.
    pub busy: bool,
    buttons: Vec<(Choice, Rect)>,
}

impl RemotePopup {
    pub fn new(address: String) -> Self {
        Self {
            address,
            ..Self::default()
        }
    }

    pub fn draw(&mut self, f: &mut Frame) {
        let size = (Constraint::Length(60), Constraint::Length(11));
        let area = f.area().centered(size.0, size.1);
        f.render_widget(Clear, area);
        let block = Block::bordered().title(" Mandor on another computer ");
        let inner = block.inner(area);
        f.render_widget(block, area);
        let row = |y: u16, height: u16| {
            let width = inner.width.saturating_sub(2);
            Rect::new(inner.x + 1, inner.y + y, width, height).intersection(inner)
        };
        f.render_widget(
            Paragraph::new("SSH address, such as ana@192.168.1.20"),
            row(0, 1),
        );
        // The end is what the user types, so it stays visible.
        let wide = usize::from(row(1, 1).width).saturating_sub(1);
        let skip = self.address.chars().count().saturating_sub(wide);
        let shown: String = self.address.chars().skip(skip).collect();
        let field = Paragraph::new(format!("{shown}█")).style(Style::new().fg(Color::LightCyan));
        f.render_widget(field, row(1, 1));

        let text = match () {
            () if self.busy => "Connecting…",
            () if self.sure => "This stops all leaders and workers there, and locks the vault.",
            () if !self.note.is_empty() => &self.note,
            () => "OPEN shows it in a new window. It keeps working there when you close that.",
        };
        f.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), row(3, 4));

        let lock = if self.sure { "[Y LOCK]" } else { "[LOCK]" };
        let all = [
            (Choice::Open, "[ENTER OPEN]", Style::new().green().bold()),
            (Choice::Lock, lock, Style::new().red().bold()),
            (Choice::Close, "[ESC CLOSE]", Style::new()),
        ];
        self.buttons.clear();
        let mut x = inner.x + 1;
        for (choice, label, style) in all {
            let area = Rect::new(x, inner.y + 8, label.len() as u16, 1).intersection(inner);
            f.render_widget(Paragraph::new(label).style(style), area);
            self.buttons.push((choice, area));
            x += label.len() as u16 + 2;
        }
    }

    pub fn paste(&mut self, text: &str) {
        self.sure = false;
        self.address
            .extend(text.trim().chars().filter(|c| !c.is_control()));
    }

    pub fn on_key(&mut self, k: &KeyEvent) -> Option<Choice> {
        match k.code {
            KeyCode::Esc => return self.pick(Choice::Close),
            KeyCode::Enter => return self.pick(Choice::Open),
            KeyCode::Char('y' | 'Y') if self.sure => return self.pick(Choice::Lock),
            KeyCode::Char('u') if k.modifiers == KeyModifiers::CONTROL => self.address.clear(),
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => {
                self.address.push(c);
            }
            KeyCode::Backspace => drop(self.address.pop()),
            _ => return None,
        }
        self.sure = false;
        None
    }

    pub fn on_mouse(&mut self, m: &MouseEvent) -> Option<Choice> {
        if !matches!(m.kind, MouseEventKind::Down(_)) {
            return None;
        }
        let pos = Position::new(m.column, m.row);
        let hit = self.buttons.iter().find(|(_, area)| area.contains(pos))?.0;
        self.pick(hit)
    }

    fn pick(&mut self, choice: Choice) -> Option<Choice> {
        let first = choice == Choice::Lock && !self.sure;
        self.sure = first;
        (choice == Choice::Close || !(first || self.busy)).then_some(choice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_twice_before_locking() {
        let mut popup = RemotePopup::new("ana@pc".into());
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 20)).unwrap();
        let mut shown = |popup: &mut RemotePopup| {
            term.draw(|f| popup.draw(f)).unwrap();
            term.backend().to_string()
        };
        assert!(shown(&mut popup).contains("[ENTER OPEN]  [LOCK]  [ESC CLOSE]"));
        let click = |popup: &mut RemotePopup| {
            let area = popup.buttons[1].1;
            popup.on_mouse(&MouseEvent {
                kind: MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: area.x,
                row: area.y,
                modifiers: KeyModifiers::NONE,
            })
        };
        assert_eq!(click(&mut popup), None);
        assert!(shown(&mut popup).contains("[Y LOCK]"));
        assert_eq!(click(&mut popup), Some(Choice::Lock));

        // Another address needs a new question.
        popup.on_mouse(&MouseEvent {
            kind: MouseEventKind::Moved,
            column: 0,
            row: 0,
            modifiers: KeyModifiers::NONE,
        });
        click(&mut popup);
        popup.paste("2\n");
        assert_eq!(popup.address, "ana@pc2");
        assert_eq!(click(&mut popup), None);

        popup.busy = true;
        assert_eq!(popup.pick(Choice::Open), None);
        assert_eq!(popup.pick(Choice::Close), Some(Choice::Close));
    }
}
