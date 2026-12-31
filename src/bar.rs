//! The button bar on the bottom row. Every Mandor function must have a button here,
//! so that everything can be used with just a mouse.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::widgets::Paragraph;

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
    Quit,
}

const BUTTONS: [(Action, &str, &str); 11] = [
    (Action::Leader, "F1", "LEADER"),
    (Action::Left, "F2", "LEFT"),
    (Action::Right, "F3", "RIGHT"),
    (Action::Search, "F4", "FIND"),
    (Action::New, "F5", "NEW"),
    (Action::Inbox, "F6", "INBOX"),
    (Action::Workers, "F7", "WORKER"),
    (Action::Alerts, "F8", "NOTIF"),
    // Without a key, because the other keys belong to Claude Code.
    (Action::Awake, "", "AWAKE"),
    (Action::Remote, "", "REMOTE"),
    (Action::Quit, "^Q", "QUIT"),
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
    let mac_only = matches!(action, Action::Alerts | Action::Awake | Action::Remote);
    !mac_only || cfg!(any(target_os = "macos", test))
}

fn short<'a>(key: &'a str, label: &'a str) -> &'a str {
    if key.is_empty() { &label[..2] } else { key }
}

/// Position of each button. The narrower the screen, the shorter the labels.
fn buttons(area: Rect) -> Vec<(Action, Rect, String)> {
    let styles: [fn(&str, &str) -> String; 4] = [
        |key, label| format!("[{}]", format!("{key} {label}").trim_start()),
        |_, label| format!("[{label}]"),
        |key, label| format!("[{}]", short(key, label)),
        |key, label| short(key, label).to_string(),
    ];
    // On a very narrow screen there is only room for what is needed all the time.
    let room = |action| action != Action::Remote || area.width >= 32;
    let mut all = BUTTONS.to_vec();
    all.retain(|b| works_here(b.0) && room(b.0));
    let texts = styles.map(|style| {
        let texts = all.iter().map(|(_, key, label)| style(key, label));
        texts.collect::<Vec<_>>()
    });
    let width = |texts: &[String]| texts.iter().map(|t| t.len() + 1).sum::<usize>();
    let fits = |texts: &&Vec<String>| width(&texts[..]) <= usize::from(area.width) + 1;
    let texts = texts.iter().find(fits).unwrap_or(&texts[3]).clone();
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
        x += width + 1;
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

    #[test]
    fn every_button_fits_and_is_clickable() {
        for width in [30, 40, 60, 80, 120] {
            let area = Rect::new(0, 9, width, 1);
            for (action, rect, text) in buttons(area) {
                assert_eq!(usize::from(rect.width), text.len(), "{action:?} in {width}");
                assert_eq!(at(area, rect.as_position()), Some(action));
            }
        }
    }
}
