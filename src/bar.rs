//! The button bar on the bottom row. Every Mandor function must have a button here,
//! so that everything can be used with just a mouse.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::widgets::Paragraph;

use crate::language::{en, t};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Leader,
    New,
    Left,
    Right,
    Search,
    Inbox,
    Workers,
    Alerts,
    /// Keep the Mac awake while Claude works.
    Awake,
    /// Mandor on another computer.
    Remote,
    /// Telegram groups that get the news.
    Phone,
    Quit,
}

const BUTTONS: [(Action, &str, &str); 12] = [
    (Action::Leader, "F1", en("LEADER")),
    (Action::Left, "F2", en("LEFT")),
    (Action::Right, "F3", en("RIGHT")),
    (Action::Search, "F4", en("FIND")),
    (Action::New, "F5", en("NEW")),
    (Action::Inbox, "F6", en("INBOX")),
    (Action::Workers, "F7", en("WORKER")),
    (Action::Alerts, "F8", en("NOTIF")),
    // Without a key, because the other keys belong to Claude Code.
    (Action::Awake, "", en("AWAKE")),
    (Action::Phone, "", en("PHONE")),
    (Action::Remote, "", en("REMOTE")),
    (Action::Quit, "^Q", en("QUIT")),
];

pub fn from_key(k: &KeyEvent) -> Option<Action> {
    match (k.code, k.modifiers) {
        (KeyCode::F(1), KeyModifiers::NONE) => Some(Action::Leader),
        (KeyCode::F(2), KeyModifiers::NONE) => Some(Action::Left),
        (KeyCode::F(3), KeyModifiers::NONE) => Some(Action::Right),
        (KeyCode::F(4), KeyModifiers::NONE) => Some(Action::Search),
        (KeyCode::F(5), KeyModifiers::NONE) => Some(Action::New),
        (KeyCode::F(6), KeyModifiers::NONE) => Some(Action::Inbox),
        (KeyCode::F(7), KeyModifiers::NONE) => Some(Action::Workers),
        (KeyCode::F(8), KeyModifiers::NONE) => Some(Action::Alerts).filter(|a| works_here(*a)),
        (KeyCode::Char('q'), KeyModifiers::CONTROL) => Some(Action::Quit),
        _ => None,
    }
}

/// These use programs of macOS.
fn works_here(action: Action) -> bool {
    let mac_only = matches!(action, Action::Awake | Action::Remote);
    !mac_only || cfg!(any(target_os = "macos", test))
}

fn short<'a>(key: &'a str, label: &'a str) -> &'a str {
    if key.is_empty() { &label[..2] } else { key }
}

/// Position of each button. The narrower the screen, the shorter the labels.
fn buttons(area: Rect) -> Vec<(Action, Rect, String)> {
    // The space between two buttons, and the text of each.
    type Style = (usize, fn(&str, &str) -> String);
    let full = |key: &str, label: &str| format!("[{}]", format!("{key} {label}").trim_start());
    let styles: [Style; 5] = [
        (1, full),
        (0, full),
        (1, |_, label| format!("[{label}]")),
        (1, |key, label| format!("[{}]", short(key, label))),
        (1, |key, label| short(key, label).to_string()),
    ];
    // On a very narrow screen there is only room for what is needed all the time.
    let room = |action| !matches!(action, Action::Remote | Action::Phone) || area.width >= 36;
    let mut all = BUTTONS
        .map(|(action, key, label)| (action, key, t(label)))
        .to_vec();
    all.retain(|b| works_here(b.0) && room(b.0));
    let texts = styles.map(|(gap, style)| {
        let texts = all.iter().map(|(_, key, label)| style(key, label));
        (gap, texts.collect::<Vec<_>>())
    });
    let fits = |(gap, texts): &&(usize, Vec<String>)| {
        texts.iter().map(|t| t.len() + gap).sum::<usize>() <= usize::from(area.width) + gap
    };
    let (gap, texts) = texts.iter().find(fits).unwrap_or(&texts[4]).clone();
    let mut x = area.x;
    let mut out = Vec::new();
    for ((action, ..), text) in all.into_iter().zip(texts) {
        let width = text.len() as u16;
        if action == Action::Quit {
            x = x.max(area.right().saturating_sub(width));
        }
        out.push((
            action,
            Rect::new(x, area.y, width, 1).intersection(area),
            text,
        ));
        x += width + gap as u16;
    }
    out
}

/// The free space in front of the last button.
pub fn gap(area: Rect) -> Rect {
    let all = buttons(area);
    let [.., (_, before, _), (_, last, _)] = &all[..] else {
        return Rect::ZERO;
    };
    let x = before.right() + 3;
    let end = last.x.saturating_sub(2);
    Rect::new(x, area.y, end.saturating_sub(x), 1).intersection(area)
}

pub fn at(area: Rect, pos: Position) -> Option<Action> {
    let hit = buttons(area).into_iter().find(|(_, r, _)| r.contains(pos));
    hit.map(|(action, ..)| action)
}

/// `on`: functions that are on; their buttons are coloured and bold.
pub fn draw(f: &mut Frame, area: Rect, on: &[Action]) {
    for (action, rect, text) in buttons(area) {
        let style = match action {
            Action::Quit => Style::new().fg(Color::LightRed),
            // Stands out, because something is waiting for a decision.
            Action::Inbox if on.contains(&action) => Style::new().fg(Color::LightYellow).bold(),
            a if on.contains(&a) => Style::new().fg(Color::LightCyan).bold(),
            _ => Style::new(),
        };
        f.render_widget(Paragraph::new(text).style(style), rect);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language::{Language, set};

    #[test]
    fn every_button_fits_and_is_clickable() {
        let languages = [Language::English, Language::Indonesian];
        let widths = [30, 40, 60, 80, 112, 120].map(|w| languages.map(|l| (w, l)));
        for (width, language) in widths.into_iter().flatten() {
            set(language);
            let area = Rect::new(0, 9, width, 1);
            for (action, rect, text) in buttons(area) {
                assert_eq!(usize::from(rect.width), text.len(), "{action:?} in {width}");
                assert_eq!(at(area, rect.as_position()), Some(action));
            }
        }
    }
}
