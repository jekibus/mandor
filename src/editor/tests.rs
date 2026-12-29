//! Tests typing in the editor.

use crossterm::event::MouseEventKind as Kind;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers as Mods, MouseButton, MouseEvent};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;

fn press(e: &mut Editor, code: KeyCode, mods: Mods) -> Outcome {
    e.on_key(&KeyEvent::new(code, mods))
}

fn write(e: &mut Editor, text: &str) {
    for c in text.chars() {
        press(e, KeyCode::Char(c), Mods::NONE);
    }
}

fn screen(e: &mut Editor, width: u16, height: u16) -> (Vec<String>, (u16, u16)) {
    let mut term = Terminal::new(TestBackend::new(width, height)).unwrap();
    term.draw(|f| e.draw(f, f.area(), true)).unwrap();
    let cursor = term.get_cursor_position().unwrap();
    let text = term.backend().to_string();
    let rows = text
        .lines()
        .map(|l| l.split('"').nth(1).unwrap().trim_end().into());
    (rows.collect(), (cursor.x, cursor.y))
}

#[test]
fn typing_undo_and_redo() {
    let mut e = Editor::new("");
    write(&mut e, "hello");
    let clean = e.state();
    e.seal();
    press(&mut e, KeyCode::Enter, Mods::NONE);
    write(&mut e, "world");
    assert_eq!(e.text.whole(), "hello\nworld");
    press(&mut e, KeyCode::Char('z'), Mods::CONTROL);
    assert_eq!((e.text.whole().as_str(), e.state()), ("hello", clean));
    press(&mut e, KeyCode::Char('y'), Mods::CONTROL);
    assert_eq!(e.text.whole(), "hello\nworld");
    assert_eq!(e.cursor, Pos { line: 1, at: 5 });
    press(&mut e, KeyCode::Char('z'), Mods::CONTROL);
    press(&mut e, KeyCode::Char('z'), Mods::CONTROL);
    assert!(e.text.is_empty());
    assert_eq!(
        press(&mut e, KeyCode::Char('s'), Mods::CONTROL),
        Outcome::Save
    );
}

#[test]
fn enter_and_tab_follow_the_indent() {
    let mut e = Editor::new("if x\n  a");
    press(&mut e, KeyCode::End, Mods::CONTROL);
    press(&mut e, KeyCode::Enter, Mods::NONE);
    write(&mut e, "b");
    assert_eq!(e.text.whole(), "if x\n  a\n  b");
    press(&mut e, KeyCode::Char('a'), Mods::CONTROL);
    press(&mut e, KeyCode::Tab, Mods::NONE);
    assert_eq!(e.text.whole(), "  if x\n    a\n    b");
    press(&mut e, KeyCode::BackTab, Mods::SHIFT);
    press(&mut e, KeyCode::BackTab, Mods::SHIFT);
    assert_eq!(e.text.whole(), "if x\na\nb");
    // The selection stays, so it can be replaced right away.
    write(&mut e, "z");
    assert_eq!(e.text.whole(), "z");
}

#[test]
fn selects_copies_and_moves_lines() {
    let mut e = Editor::new("soft dim\ntire");
    press(&mut e, KeyCode::Right, Mods::CONTROL | Mods::SHIFT);
    assert_eq!(
        e.selection().map(|s| e.text.slice(s.0, s.1)).unwrap(),
        "soft"
    );
    press(&mut e, KeyCode::Char('x'), Mods::CONTROL);
    press(&mut e, KeyCode::End, Mods::CONTROL);
    press(&mut e, KeyCode::Char('v'), Mods::CONTROL);
    assert_eq!(e.text.whole(), " dim\ntiresoft");
    press(&mut e, KeyCode::Up, Mods::ALT);
    assert_eq!(e.text.whole(), "tiresoft\n dim");
    press(&mut e, KeyCode::Char('u'), Mods::CONTROL);
    assert_eq!(e.text.whole(), "\n dim");
    e.paste("a\r\nb\rc");
    assert_eq!(e.text.whole(), "a\nb\nc\n dim");
    e.locked = true;
    write(&mut e, "x");
    assert!(e.refused && e.text.whole() == "a\nb\nc\n dim");
}

#[test]
fn draws_wrapped_lines_and_cursor() {
    let mut e = Editor::new("abcdefghij\n\tx日本\r\nfinal");
    // Number 1 column, gap 2, and 1 for the cursor: 6 left.
    let (rows, cursor) = screen(&mut e, 10, 5);
    assert_eq!(
        rows,
        ["1  abcdef", "   ghij", "2      x", "   日本", "3  final"]
    );
    assert_eq!(cursor, (3, 0));
    press(&mut e, KeyCode::End, Mods::NONE);
    assert_eq!(screen(&mut e, 10, 5).1, (7, 1));
    press(&mut e, KeyCode::Down, Mods::NONE);
    press(&mut e, KeyCode::Down, Mods::NONE);
    press(&mut e, KeyCode::Down, Mods::NONE);
    // Back to the original column even after crossing other lines.
    assert_eq!(screen(&mut e, 10, 5).1, (7, 4));
    // The cursor is always visible on a short screen.
    assert_eq!(screen(&mut e, 10, 2).0[1], "3  final");
    press(&mut e, KeyCode::Home, Mods::CONTROL);
    assert_eq!(screen(&mut e, 10, 2).0, ["1  abcdef", "   ghij"]);
}

#[test]
fn mouse_places_and_selects() {
    let mut e = Editor::new("soft dim\ntire");
    screen(&mut e, 20, 5);
    let mut mouse = |kind, column, row| {
        e.on_mouse(&MouseEvent {
            kind,
            column,
            row,
            modifiers: Mods::NONE,
        });
        (e.cursor, e.selection().map(|s| e.text.slice(s.0, s.1)))
    };
    let left = MouseButton::Left;
    assert_eq!(mouse(Kind::Down(left), 5, 0).0, Pos { line: 0, at: 2 });
    let picked = mouse(Kind::Drag(left), 5, 1).1;
    assert_eq!(picked.as_deref(), Some("ft dim\nti"));
    // Below the text: end of the text.
    assert_eq!(
        mouse(Kind::Down(left), 3, 4),
        (Pos { line: 1, at: 4 }, None)
    );
    mouse(Kind::Down(left), 9, 0);
    assert_eq!(mouse(Kind::Down(left), 9, 0).1.as_deref(), Some("dim"));
    assert_eq!(mouse(Kind::Down(left), 9, 0).1.as_deref(), Some("soft dim"));
}
