//! Passes keyboard, pasted text, and mouse to the open session.

use alacritty_terminal::grid::Scroll;
use alacritty_terminal::term::TermMode;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

use crate::input;
use crate::session::Session;

const SCROLL_LINES: i32 = 3;

pub fn key(s: &Session, k: &KeyEvent) {
    let bytes = input::key(k, s.mode());
    if !bytes.is_empty() {
        s.scroll(Scroll::Bottom);
        s.send(bytes);
    }
}

pub fn paste(s: &Session, text: &str) {
    s.scroll(Scroll::Bottom);
    s.send(input::paste(text, s.mode()));
}

/// Returns `true` if the screen needs to be redrawn.
pub fn mouse(s: &Session, m: MouseEvent, area: Rect) -> bool {
    let mode = s.mode();
    if mode.intersects(TermMode::MOUSE_MODE) {
        let col = m.column.clamp(area.x, area.right() - 1) - area.x;
        let row = m.row.clamp(area.y, area.bottom() - 1) - area.y;
        s.send(input::mouse(m.kind, m.modifiers, col, row, mode));
        return false;
    }
    let (delta, arrow) = match m.kind {
        MouseEventKind::ScrollUp => (SCROLL_LINES, KeyCode::Up),
        MouseEventKind::ScrollDown => (-SCROLL_LINES, KeyCode::Down),
        _ => return false,
    };
    // Fullscreen programs have no history, so scrolling is sent as arrow keys.
    if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
        let key = input::key(&KeyEvent::new(arrow, KeyModifiers::NONE), mode);
        s.send(key.repeat(SCROLL_LINES as usize));
        return false;
    }
    s.scroll(Scroll::Delta(delta));
    true
}
