//! Tests the tab arrangement.

use super::*;
use crate::files::Viewer;

fn file(path: &str) -> Tab {
    let viewer = Viewer::new(Place::default(), path.into(), Mode::Full);
    Tab::File(Box::new(FileTab::new(viewer)))
}

fn seen(desk: &Desk) -> String {
    let pane = |p: &Pane| {
        let tab = |(i, t): (usize, &Tab)| match i == p.active {
            true => format!("*{}", t.title(false)),
            false => t.title(false),
        };
        let tabs: Vec<_> = p.tabs.iter().enumerate().map(tab).collect();
        tabs.join(" ")
    };
    format!("{} | {}", pane(&desk.panes[0]), pane(&desk.panes[1]))
}

#[test]
fn new_tabs_open_below_claude() {
    let mut desk = Desk::default();
    desk.add(file("src/a"));
    desk.add(file("b"));
    assert_eq!(seen(&desk), "*MANDOR | a *b");
    // Typing still goes to Claude.
    assert!(desk.split && desk.focus == TOP);
    assert_eq!(desk.find(&Place::default(), "src/a"), Some((BOTTOM, 0)));
    desk.close(BOTTOM, 0);
    assert_eq!(seen(&desk), "*MANDOR | *b");
    desk.close(BOTTOM, 0);
    desk.close(TOP, 0);
    assert_eq!(seen(&desk), "*MANDOR | ");
    assert!(!desk.split);
}

#[test]
fn tabs_move_between_rows() {
    let mut desk = Desk::default();
    desk.add(file("a"));
    desk.add(file("b"));
    desk.shift(BOTTOM);
    assert_eq!(seen(&desk), "MANDOR *b | *a");
    assert_eq!(desk.focus, TOP);
    desk.focus = BOTTOM;
    desk.unsplit();
    assert_eq!(seen(&desk), "MANDOR b *a | ");
    desk.split();
    assert_eq!(seen(&desk), "*MANDOR b | *a");
    // Claude never moves away from the top.
    desk.show_claude();
    desk.shift(TOP);
    assert_eq!(seen(&desk), "*MANDOR b | *a");
}
