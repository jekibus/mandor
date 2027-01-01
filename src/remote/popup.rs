//! The [REMOTE] popup: the address, the sites shared with that computer, and buttons to open or
//! lock it.

use crate::language::t;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Open,
    Share,
    Lock,
    Close,
}

#[derive(Default)]
pub struct RemotePopup {
    pub address: String,
    /// Sites it may open through this computer.
    pub sites: String,
    pub shared: bool,
    /// Typing goes to the sites, not to the address.
    second: bool,
    /// What happened last, for example that it is locked.
    pub note: String,
    /// Locking stops everything there, so it is asked twice.
    sure: bool,
    /// Waiting for the other computer.
    pub busy: bool,
    buttons: Vec<(Choice, Rect)>,
    fields: [Rect; 2],
}

impl RemotePopup {
    pub fn new(address: String, sites: String, shared: bool) -> Self {
        Self {
            address,
            sites,
            shared,
            ..Self::default()
        }
    }

    pub fn draw(&mut self, f: &mut Frame) {
        let size = (Constraint::Length(60), Constraint::Length(14));
        let area = f.area().centered(size.0, size.1);
        f.render_widget(Clear, area);
        let block = Block::bordered().title(t(" Mandor on another computer "));
        let inner = block.inner(area);
        f.render_widget(block, area);
        let row = |y: u16, height: u16| {
            let width = inner.width.saturating_sub(2);
            Rect::new(inner.x + 1, inner.y + y, width, height).intersection(inner)
        };
        let fields = [
            (t("SSH address, such as ana@192.168.1.20"), &self.address),
            (
                t("Sites it may open through here: 10.0.0.5:8000"),
                &self.sites,
            ),
        ];
        for (i, (label, value)) in fields.into_iter().enumerate() {
            let at = i as u16 * 3;
            f.render_widget(Paragraph::new(label), row(at, 1));
            let place = row(at + 1, 1);
            // The end is what the user types, so it stays visible.
            let wide = usize::from(place.width).saturating_sub(1);
            let skip = value.chars().count().saturating_sub(wide);
            let shown: String = value.chars().skip(skip).collect();
            let typing = self.second == (i == 1);
            let field = format!("{shown}{}", if typing { "█" } else { "" });
            let color = Style::new().fg(Color::LightCyan);
            f.render_widget(Paragraph::new(field).style(color), place);
            self.fields[i] = Rect {
                y: row(at, 1).y,
                height: 2,
                ..place
            }
            .intersection(inner);
        }

        let text = match () {
            () if self.busy => t("Connecting…"),
            () if self.sure => t("This stops all leaders and workers there, and locks the vault."),
            () if !self.note.is_empty() => &self.note,
            () if self.shared => {
                t("Its agents can open these sites while its window is open. SHARE OFF stops that.")
            }
            () => t("OPEN shows it in a new window. It keeps working there when you close that."),
        };
        f.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), row(6, 4));

        let lock = if self.sure {
            t("[Y LOCK]")
        } else {
            t("[LOCK]")
        };
        let (share, style) = match self.shared {
            true => (t("[SHARE OFF]"), Style::new().fg(Color::LightCyan).bold()),
            false => (t("[SHARE]"), Style::new()),
        };
        let all = [
            (Choice::Open, t("[ENTER OPEN]"), Style::new().green().bold()),
            (Choice::Share, share, style),
            (Choice::Lock, lock, Style::new().red().bold()),
            (Choice::Close, t("[ESC CLOSE]"), Style::new()),
        ];
        self.buttons.clear();
        let mut x = inner.x + 1;
        for (choice, label, style) in all {
            let area = Rect::new(x, inner.y + 11, label.len() as u16, 1).intersection(inner);
            f.render_widget(Paragraph::new(label).style(style), area);
            self.buttons.push((choice, area));
            x += label.len() as u16 + 2;
        }
    }

    fn typed(&mut self) -> &mut String {
        match self.second {
            true => &mut self.sites,
            false => &mut self.address,
        }
    }

    pub fn paste(&mut self, text: &str) {
        self.sure = false;
        self.typed()
            .extend(text.trim().chars().filter(|c| !c.is_control()));
    }

    pub fn on_key(&mut self, k: &KeyEvent) -> Option<Choice> {
        match k.code {
            KeyCode::Esc => return self.pick(Choice::Close),
            KeyCode::Enter => return self.pick(Choice::Open),
            KeyCode::Char('y' | 'Y') if self.sure => return self.pick(Choice::Lock),
            KeyCode::Char('u') if k.modifiers == KeyModifiers::CONTROL => self.typed().clear(),
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => {
                self.second = !self.second;
            }
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => {
                self.typed().push(c);
            }
            KeyCode::Backspace => drop(self.typed().pop()),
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
        if let Some(i) = self.fields.iter().position(|area| area.contains(pos)) {
            self.second = i == 1;
        }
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
        let mut popup = RemotePopup::new("ana@pc".into(), String::new(), false);
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 20)).unwrap();
        let mut shown = |popup: &mut RemotePopup| {
            term.draw(|f| popup.draw(f)).unwrap();
            term.backend().to_string()
        };
        assert!(shown(&mut popup).contains("[ENTER OPEN]  [SHARE]  [LOCK]  [ESC CLOSE]"));
        let click = |popup: &mut RemotePopup| {
            let area = popup.buttons[2].1;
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

        // Typing goes where the user clicked.
        let site = popup.fields[1];
        popup.on_mouse(&MouseEvent {
            kind: MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: site.x,
            row: site.y + 1,
            modifiers: KeyModifiers::NONE,
        });
        popup.paste("10.0.0.5:8000");
        popup.shared = true;
        assert!(shown(&mut popup).contains("10.0.0.5:8000█"));
        assert!(shown(&mut popup).contains("[SHARE OFF]"));
        assert_eq!(popup.address, "ana@pc2");
        assert_eq!(popup.pick(Choice::Share), Some(Choice::Share));

        popup.busy = true;
        assert_eq!(popup.pick(Choice::Open), None);
        assert_eq!(popup.pick(Choice::Close), Some(Choice::Close));
    }
}
