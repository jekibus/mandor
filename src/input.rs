//! Translates keyboard and mouse into the bytes that programs in a terminal understand.

use alacritty_terminal::term::TermMode;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers as Mods, MouseButton, MouseEventKind};

pub fn key(ev: &KeyEvent, mode: TermMode) -> Vec<u8> {
    let (ctrl, alt, shift) = (
        ev.modifiers.contains(Mods::CONTROL),
        ev.modifiers.contains(Mods::ALT),
        ev.modifiers.contains(Mods::SHIFT),
    );
    let modifier = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let mut out = Vec::new();
    match ev.code {
        KeyCode::Char(c) => {
            if alt {
                out.push(0x1b);
            }
            match ctrl.then(|| control(c)).flatten() {
                Some(b) => out.push(b),
                None => out.extend(c.to_string().bytes()),
            }
        }
        // Shift+Enter is sent like Option+Enter: a new line in Claude Code.
        KeyCode::Enter if alt || shift => out.extend(b"\x1b\r"),
        KeyCode::Enter => out.push(b'\r'),
        KeyCode::Tab => out.push(b'\t'),
        KeyCode::BackTab => out.extend(b"\x1b[Z"),
        KeyCode::Esc => out.push(0x1b),
        KeyCode::Backspace => {
            if alt {
                out.push(0x1b);
            }
            out.push(if ctrl { 0x08 } else { 0x7f });
        }
        KeyCode::Up => cursor(&mut out, b'A', modifier, mode),
        KeyCode::Down => cursor(&mut out, b'B', modifier, mode),
        KeyCode::Right => cursor(&mut out, b'C', modifier, mode),
        KeyCode::Left => cursor(&mut out, b'D', modifier, mode),
        KeyCode::Home => cursor(&mut out, b'H', modifier, mode),
        KeyCode::End => cursor(&mut out, b'F', modifier, mode),
        KeyCode::Insert => tilde(&mut out, 2, modifier),
        KeyCode::Delete => tilde(&mut out, 3, modifier),
        KeyCode::PageUp => tilde(&mut out, 5, modifier),
        KeyCode::PageDown => tilde(&mut out, 6, modifier),
        KeyCode::F(n @ 1..=4) if modifier == 1 => out.extend([0x1b, b'O', b'O' + n]),
        KeyCode::F(n @ 1..=4) => out.extend(format!("\x1b[1;{modifier}").bytes().chain([b'O' + n])),
        KeyCode::F(n @ 5..=12) => {
            let code = [15, 17, 18, 19, 20, 21, 23, 24][usize::from(n) - 5];
            tilde(&mut out, code, modifier);
        }
        _ => {}
    }
    out
}

fn control(c: char) -> Option<u8> {
    match c.to_ascii_lowercase() {
        c @ 'a'..='z' => Some(c as u8 - b'a' + 1),
        ' ' | '@' | '2' => Some(0),
        '[' | '3' => Some(0x1b),
        // crossterm reports the bytes 0x1c..=0x1f as Ctrl+4..7.
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '-' | '/' | '7' => Some(0x1f),
        _ => None,
    }
}

fn cursor(out: &mut Vec<u8>, end: u8, modifier: u8, mode: TermMode) {
    if modifier > 1 {
        out.extend(format!("\x1b[1;{modifier}").bytes());
    } else if mode.contains(TermMode::APP_CURSOR) {
        out.extend(b"\x1bO");
    } else {
        out.extend(b"\x1b[");
    }
    out.push(end);
}

fn tilde(out: &mut Vec<u8>, code: u8, modifier: u8) {
    let text = match modifier {
        1 => format!("\x1b[{code}~"),
        m => format!("\x1b[{code};{m}~"),
    };
    out.extend(text.bytes());
}

pub fn paste(text: &str, mode: TermMode) -> Vec<u8> {
    if mode.contains(TermMode::BRACKETED_PASTE) {
        // Drop ESC so that pasted content cannot end paste mode early.
        let clean = text.replace('\x1b', "");
        format!("\x1b[200~{clean}\x1b[201~").into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

/// Mouse reports for programs that ask for them. `col` and `row` start at 0.
pub fn mouse(kind: MouseEventKind, mods: Mods, col: u16, row: u16, mode: TermMode) -> Vec<u8> {
    let button = |b| match b {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
    };
    let drag = mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION);
    let (mut code, release) = match kind {
        MouseEventKind::Down(b) => (button(b), false),
        MouseEventKind::Up(b) => (button(b), true),
        MouseEventKind::Drag(b) if drag => (button(b) + 32, false),
        MouseEventKind::Moved if mode.contains(TermMode::MOUSE_MOTION) => (35, false),
        MouseEventKind::ScrollUp => (64, false),
        MouseEventKind::ScrollDown => (65, false),
        MouseEventKind::ScrollLeft => (66, false),
        MouseEventKind::ScrollRight => (67, false),
        _ => return Vec::new(),
    };
    code += 4 * u8::from(mods.contains(Mods::SHIFT))
        + 8 * u8::from(mods.contains(Mods::ALT))
        + 16 * u8::from(mods.contains(Mods::CONTROL));
    if mode.contains(TermMode::SGR_MOUSE) {
        let end = if release { 'm' } else { 'M' };
        return format!("\x1b[<{code};{};{}{end}", col + 1, row + 1).into_bytes();
    }
    // The old format only reaches column and row 223.
    if col > 222 || row > 222 {
        return Vec::new();
    }
    let code = if release { 3 } else { code };
    vec![0x1b, b'[', b'M', 32 + code, 33 + col as u8, 33 + row as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode, mods: Mods) -> Vec<u8> {
        key(&KeyEvent::new(code, mods), TermMode::NONE)
    }

    #[test]
    fn keys() {
        assert_eq!(press(KeyCode::Char('c'), Mods::CONTROL), [3]);
        assert_eq!(press(KeyCode::Char('é'), Mods::NONE), "é".as_bytes());
        assert_eq!(press(KeyCode::Char('b'), Mods::ALT), b"\x1bb");
        assert_eq!(press(KeyCode::Enter, Mods::SHIFT), b"\x1b\r");
        assert_eq!(press(KeyCode::Up, Mods::NONE), b"\x1b[A");
        assert_eq!(press(KeyCode::Left, Mods::CONTROL), b"\x1b[1;5D");
        assert_eq!(press(KeyCode::F(1), Mods::NONE), b"\x1bOP");
        assert_eq!(press(KeyCode::F(5), Mods::NONE), b"\x1b[15~");
        let up = KeyEvent::new(KeyCode::Up, Mods::NONE);
        assert_eq!(key(&up, TermMode::APP_CURSOR), b"\x1bOA");
    }

    #[test]
    fn paste_cannot_escape_brackets() {
        let got = paste("a\x1b[201~b", TermMode::BRACKETED_PASTE);
        assert_eq!(got, b"\x1b[200~a[201~b\x1b[201~");
        assert_eq!(paste("a\nb", TermMode::NONE), b"a\rb");
    }

    #[test]
    fn mouse_reports() {
        let sgr = TermMode::SGR_MOUSE | TermMode::MOUSE_REPORT_CLICK;
        let down = MouseEventKind::Down(MouseButton::Left);
        assert_eq!(mouse(down, Mods::NONE, 4, 2, sgr), b"\x1b[<0;5;3M");
        let up = MouseEventKind::Up(MouseButton::Left);
        assert_eq!(mouse(up, Mods::NONE, 4, 2, sgr), b"\x1b[<0;5;3m");
        assert!(mouse(MouseEventKind::Moved, Mods::NONE, 0, 0, sgr).is_empty());
    }
}
