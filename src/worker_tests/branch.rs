//! Tests giving a worker its next branch through the leader's command.

use super::{approve, ask, propose, setup};
use crate::store::Store;

#[test]
fn leader_switches_only_an_idle_worker() {
    let (mut ui, home) = setup();
    for name in ["one", "two"] {
        propose(&mut ui, name);
        approve(&mut ui);
        ui.shows(&format!("●  {name} job"));
    }
    let load = || Store::load(&home, &home.join(".mandor")).unwrap();
    let id = load().workers("alfa")[0].session_id.clone();
    let to = |ui: &mut _, branch| ask(ui, &["worker", "branch", "one", "--branch", branch]);

    ask(&mut ui, &["hook", &id, "UserPromptSubmit", ""]);
    let busy = to(&mut ui, "fix/2");
    assert!(!busy.ok && busy.text.contains("still working"));
    ask(&mut ui, &["hook", &id, "Stop", "done"]);
    let taken = to(&mut ui, "mandor/two");
    assert!(
        !taken.ok && taken.text.contains("worker two"),
        "{}",
        taken.text
    );
    let done = to(&mut ui, "fix/2");
    assert!(done.ok, "{}", done.text);

    // Kept for the next time Mandor opens.
    let saved = load().workers("alfa")[0].clone();
    assert_eq!(
        (saved.branch.as_str(), &saved.earlier[..]),
        ("fix/2", &["mandor/one".into()][..])
    );
    let list = ask(&mut ui, &["worker", "list"]).text;
    assert!(list.contains("branch fix/2, earlier branches mandor/one"));
    assert!(
        to(&mut ui, "mandor/one")
            .text
            .contains("back on its earlier branch")
    );
}
