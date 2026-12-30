//! Tests moving issues on the project board.

use std::fs;

use super::{ask, setup};

#[test]
fn leader_moves_issues_of_its_own_projects() {
    let (mut ui, home) = setup();
    let line = |to| {
        [
            "issue",
            "move",
            "#7,12",
            "--project",
            "shop",
            "--to",
            to,
            "--assign",
            "me",
        ]
    };
    assert_eq!(ask(&mut ui, &line("WIP")).text, "moved");
    let moved = fs::read_to_string(home.join("shop/moved")).unwrap();
    assert_eq!(moved, "[7, 12] Me");
    let refused = ask(&mut ui, &line("Doing"));
    assert!(!refused.ok && refused.text.contains("Available: Todo | WIP"));
    let other = ask(
        &mut ui,
        &["issue", "move", "7", "--project", "other", "--to", "WIP"],
    );
    assert!(!other.ok);
}
