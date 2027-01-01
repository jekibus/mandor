//! The [PHONE] popup: the bot, and which project goes to which Telegram group.

use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use qrcode::{Color as Dot, EcLevel, QrCode};
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use super::Config;
use crate::language::{say, t};
use crate::text::clip;

#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    /// Use the token that was typed.
    Save,
    /// Type another token.
    Change,
    Connect(PathBuf),
    /// The group of the second project, also for the first one.
    Use(PathBuf, PathBuf),
    Test(PathBuf),
    Buttons(PathBuf),
    /// Approving new commands there.
    Commands(PathBuf),
    /// No messages until the user leaves.
    Pause,
    Off(PathBuf),
    /// Put this text on the clipboard.
    Copy(String),
    Back,
    Close,
}

#[derive(Default)]
pub struct PhonePopup {
    /// Typing a token. It is never shown.
    pub typing: bool,
    pub token: String,
    /// The project that is being connected, and the code for it.
    pub connecting: Option<(PathBuf, String)>,
    /// What happened last.
    pub note: String,
    pub busy: bool,
    first: usize,
    buttons: Vec<(Choice, Rect)>,
}

const PAUSED: &str = "[PAUSED]";
const STEPS: &str = "1. In Telegram, open @BotFather and send /newbot.\n\
2. Copy the token it gives you, and paste it here.\n\n\
Use another bot on each computer. Keep the token to yourself.";

pub fn name(project: &Path) -> String {
    let name = project.file_name().unwrap_or(project.as_os_str());
    name.to_string_lossy().into_owned()
}

/// The link that adds the bot to a group.
pub fn link(bot: &str, code: &str) -> String {
    format!("https://t.me/{bot}?startgroup={code}")
}

/// Two columns for each dot, drawn only with background colours: characters such as "▀" leave
/// gaps between the rows in some terminals. Always dark on light, because cameras need that.
fn qr(text: &str) -> Vec<Line<'static>> {
    let Ok(code) = QrCode::with_error_correction_level(text, EcLevel::L) else {
        return Vec::new();
    };
    let (wide, dots) = (code.width() as i32, code.to_colors());
    let dot = |x: i32, y: i32| {
        let inside = (0..wide).contains(&x) && (0..wide).contains(&y);
        let dark = inside && dots[(y * wide + x) as usize] == Dot::Dark;
        // Fixed black and white, which no terminal theme changes.
        let colour = Color::Indexed(if dark { 16 } else { 231 });
        Span::styled("  ", Style::new().bg(colour))
    };
    let line = |y| (-2..wide + 2).map(|x| dot(x, y)).collect();
    (-2..wide + 2).map(line).collect()
}

impl PhonePopup {
    pub fn new(typing: bool) -> Self {
        Self {
            typing,
            ..Self::default()
        }
    }

    pub fn draw(&mut self, f: &mut Frame, config: &Config, projects: &[PathBuf], paused: bool) {
        self.buttons.clear();
        if self.typing {
            self.draw_token(f, config);
        } else if let Some((project, code)) = self.connecting.clone() {
            self.draw_connect(f, config, &project, &code);
        } else {
            self.draw_list(f, config, projects, paused);
        }
    }

    fn frame(f: &mut Frame, title: String, width: u16, height: u16) -> Rect {
        let area = f
            .area()
            .centered(Constraint::Max(width), Constraint::Max(height));
        f.render_widget(Clear, area);
        let block = Block::bordered().title(title);
        let inner = block.inner(area);
        f.render_widget(block, area);
        Rect::new(
            inner.x + 1,
            inner.y,
            inner.width.saturating_sub(2),
            inner.height,
        )
    }

    fn put(
        &mut self,
        f: &mut Frame,
        area: Rect,
        x: u16,
        y: u16,
        label: &str,
        choice: Choice,
    ) -> u16 {
        let size = Line::from(label).width() as u16;
        let place = Rect::new(area.x + x, area.y + y, size, 1).intersection(area);
        let style = match choice {
            Choice::Save | Choice::Connect(_) => Style::new().green().bold(),
            Choice::Pause if label == PAUSED => Style::new().fg(Color::LightYellow).bold(),
            Choice::Off(_) => Style::new().fg(Color::LightRed),
            Choice::Buttons(_) | Choice::Commands(_) if label.ends_with("ON]") => {
                Style::new().fg(Color::LightCyan).bold()
            }
            _ => Style::new(),
        };
        f.render_widget(Paragraph::new(label).style(style), place);
        self.buttons.push((choice, place));
        x + size + 2
    }

    fn note(&self, or: &str) -> String {
        match (self.busy, self.note.is_empty()) {
            (true, _) => t("Connecting…").into(),
            (_, true) => or.into(),
            (_, false) => self.note.clone(),
        }
    }

    fn draw_token(&mut self, f: &mut Frame, config: &Config) {
        let area = Self::frame(f, t(" Phone: connect a Telegram bot ").into(), 70, 13);
        let row = |y: u16, height: u16| {
            Rect {
                y: area.y + y,
                height,
                ..area
            }
            .intersection(area)
        };
        f.render_widget(
            Paragraph::new(t(STEPS)).wrap(Wrap { trim: true }),
            row(0, 5),
        );
        let hidden = "•".repeat(self.token.chars().count().min(50));
        let field = say!("Token: {}█", hidden);
        f.render_widget(Paragraph::new(field).style(Color::LightCyan), row(6, 1));
        let note = Paragraph::new(self.note("")).wrap(Wrap { trim: true });
        f.render_widget(note, row(7, 2));
        let back = match config.token.is_empty() {
            true => (t("[ESC CLOSE]"), Choice::Close),
            false => (t("[ESC BACK]"), Choice::Back),
        };
        let x = self.put(f, area, 0, 10, back.0, back.1);
        self.put(f, area, x, 10, t("[ENTER SAVE]"), Choice::Save);
    }

    fn draw_connect(&mut self, f: &mut Frame, config: &Config, project: &Path, code: &str) {
        let link = link(&config.bot, code);
        let image = qr(&link);
        let mut groups: Vec<_> = config.groups.iter().collect();
        groups.sort_by_key(|(_, g)| g.chat);
        groups.dedup_by_key(|(_, g)| g.chat);
        let used = if groups.is_empty() {
            0
        } else {
            groups.len().min(4) as u16 + 2
        };
        let text = 7 + used + 2;
        let room = f.area().height.saturating_sub(2) >= image.len() as u16 + text;
        let shown = if room { image.len() as u16 } else { 0 };
        let title = say!(" Phone: a group for {} ", name(project));
        let area = Self::frame(f, title, 76, shown + text + 2);
        let row = |y: u16, height: u16| {
            Rect {
                y: area.y + y,
                height,
                ..area
            }
            .intersection(area)
        };
        let how = match room {
            true => t("Scan this with your phone, and pick the group:"),
            false => t(
                "Open this link on your phone, and pick the group (a taller window shows a code to scan):",
            ),
        };
        f.render_widget(Paragraph::new(how).wrap(Wrap { trim: true }), row(0, 2));
        f.render_widget(Paragraph::new(image), row(1, shown));
        let mut y = shown + 1 + u16::from(!room);
        f.render_widget(
            Paragraph::new(link.as_str()).style(Color::LightCyan),
            row(y, 1),
        );
        let command = format!("/start@{} {code}", config.bot);
        let hint = t("Is the bot already in the group? Then send this there:");
        f.render_widget(Paragraph::new(hint), row(y + 1, 1));
        f.render_widget(
            Paragraph::new(command.as_str()).style(Color::LightCyan),
            row(y + 2, 1),
        );
        let note = self.note(t("Waiting for the group…"));
        f.render_widget(
            Paragraph::new(note).wrap(Wrap { trim: true }),
            row(y + 3, 2),
        );
        y += 5;
        if !groups.is_empty() {
            f.render_widget(
                Paragraph::new(t("Or a group that is already connected:")),
                row(y, 1),
            );
            for (n, (other, group)) in groups.into_iter().take(4).enumerate() {
                let label = say!("[USE {}]", clip(&group.title, 50));
                let choice = Choice::Use(project.into(), other.clone());
                self.put(f, area, 0, y + 1 + n as u16, &label, choice);
            }
        }
        let y = area.height.saturating_sub(1);
        let x = self.put(f, area, 0, y, t("[ESC BACK]"), Choice::Back);
        let x = self.put(f, area, x, y, t("[COPY LINK]"), Choice::Copy(link));
        self.put(f, area, x, y, t("[COPY COMMAND]"), Choice::Copy(command));
    }

    fn draw_list(&mut self, f: &mut Frame, config: &Config, projects: &[PathBuf], paused: bool) {
        let rows = projects
            .len()
            .clamp(1, usize::from(f.area().height.saturating_sub(13)).max(1));
        let area = Self::frame(f, say!(" Phone: @{} ", config.bot), 102, rows as u16 + 11);
        let row = |y: u16, height: u16| {
            Rect {
                y: area.y + y,
                height,
                ..area
            }
            .intersection(area)
        };
        self.first = self.first.min(projects.len() - rows.min(projects.len()));
        if projects.is_empty() {
            f.render_widget(
                Paragraph::new(t("No projects yet. Open a leader first.")),
                row(0, 1),
            );
        }
        for (y, project) in (0..).zip(projects.iter().skip(self.first).take(rows)) {
            let own = |make: fn(PathBuf) -> Choice| make(project.clone());
            f.render_widget(Paragraph::new(clip(&name(project), 20)), row(y, 1));
            let place = Rect::new(area.x + 22, area.y + y, 16, 1).intersection(area);
            let Some(group) = config.groups.get(project) else {
                f.render_widget(Paragraph::new(t("not connected")).style(Color::Gray), place);
                self.put(f, area, 39, y, t("[CONNECT]"), own(Choice::Connect));
                continue;
            };
            f.render_widget(Paragraph::new(clip(&group.title, 15)), place);
            let x = self.put(f, area, 39, y, t("[TEST]"), own(Choice::Test));
            let label = if group.buttons {
                t("[BUTTONS ON]")
            } else {
                t("[BUTTONS OFF]")
            };
            let x = self.put(f, area, x, y, label, own(Choice::Buttons));
            let x = self.put(f, area, x, y, t("[REMOVE]"), own(Choice::Off));
            if group.buttons {
                let label = match group.commands {
                    true => t("[COMMANDS ON]"),
                    false => t("[COMMANDS OFF]"),
                };
                self.put(f, area, x, y, label, own(Choice::Commands));
            }
        }
        let about = t(
            "A group gets how many things wait for you while you are away. With BUTTONS ON it \
also gets titles, tasks, and questions, and you can decide there. Everybody in the group and \
Telegram can read them. Only you can press. With COMMANDS ON you can also approve new commands there: \
turn on two-step verification in Telegram first. PAUSE stops all messages until you leave Mandor.",
        );
        let text = Paragraph::new(self.note(about)).wrap(Wrap { trim: true });
        f.render_widget(text, row(rows as u16 + 1, 6));
        let y = area.height.saturating_sub(1);
        let x = self.put(f, area, 0, y, t("[ESC CLOSE]"), Choice::Close);
        let x = self.put(f, area, x, y, t("[CHANGE BOT]"), Choice::Change);
        let pause = if paused { PAUSED } else { t("[PAUSE]") };
        self.put(f, area, x, y, pause, Choice::Pause);
    }

    pub fn paste(&mut self, text: &str) {
        if self.typing {
            let kept = text
                .chars()
                .filter(|c| !c.is_whitespace() && !c.is_control());
            self.token.extend(kept);
        }
    }

    pub fn on_key(&mut self, k: &KeyEvent) -> Option<Choice> {
        match k.code {
            // The first button always leads back.
            KeyCode::Esc => {
                let back = |c: &&(Choice, Rect)| matches!(c.0, Choice::Back | Choice::Close);
                return self.buttons.iter().find(back).map(|b| b.0.clone());
            }
            KeyCode::Up => self.first = self.first.saturating_sub(1),
            KeyCode::Down => self.first += 1,
            _ if !self.typing || self.busy => {}
            KeyCode::Enter => return Some(Choice::Save),
            KeyCode::Char('u') if k.modifiers == KeyModifiers::CONTROL => self.token.clear(),
            KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) => self.token.push(c),
            KeyCode::Backspace => drop(self.token.pop()),
            _ => {}
        }
        None
    }

    pub fn on_mouse(&mut self, m: &MouseEvent) -> Option<Choice> {
        let pos = Position::new(m.column, m.row);
        match m.kind {
            MouseEventKind::ScrollUp => self.first = self.first.saturating_sub(1),
            MouseEventKind::ScrollDown => self.first += 1,
            MouseEventKind::Down(_) => {
                let hit = self.buttons.iter().find(|(_, area)| area.contains(pos));
                let hit = hit.map(|(choice, _)| choice.clone());
                return hit.filter(|c| !self.busy || matches!(c, Choice::Back | Choice::Close));
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use qrcode::{Color as Dot, EcLevel, QrCode};
    use ratatui::style::Color;

    #[test]
    fn draws_a_code_to_scan() {
        let link = super::link("my_mandor_bot", "0123456789abcdef");
        let lines = super::qr(&link);
        let code = QrCode::with_error_correction_level(&link, EcLevel::L).unwrap();
        assert_eq!(lines.len(), code.width() + 4);
        for (y, line) in lines.iter().enumerate() {
            assert_eq!(line.width(), 2 * lines.len(), "each dot is about square");
            for (x, span) in line.spans.iter().enumerate() {
                let inside = |n: usize| (2..code.width() + 2).contains(&n);
                let dark = inside(x) && inside(y) && code[(x - 2, y - 2)] == Dot::Dark;
                let colour = Color::Indexed(if dark { 16 } else { 231 });
                // No character that a font could draw with gaps.
                assert_eq!((span.content.trim(), span.style.bg), ("", Some(colour)));
            }
        }
    }
}
