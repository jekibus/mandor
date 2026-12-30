//! Tests account limits: shown on screen, and the account only changes if the user chooses it.

use super::{approve, ask, propose, setup_with};
use crate::store::Store;
use crate::text::now;

#[test]
fn only_the_user_changes_the_account() {
    // "sc" is on the laptop, but not checked for this project.
    let (mut ui, home) = setup_with(&["job", "me", "sc"], &["job", "me"]);
    let reset = now() + 7200;
    let used = |percent: u8| {
        format!(
            r#"{{"rate_limits":{{"five_hour":{{"used_percentage":{percent},"resets_at":{reset}}}}},
"cost":{{"total_cost_usd":1.25}}}}"#
        )
    };
    ui.shows("LIMITS");
    ui.shows("no data yet");
    // The leader uses the job account.
    assert!(ask(&mut ui, &["limits", "", &used(95)]).ok);
    ui.shows("5h  95%");
    ui.click("[INFO]");
    ui.shows("resets in 1h 59m");
    ui.shows("$1.25");
    ui.click("[ESC CLOSE]");

    propose(&mut ui, "one");
    ui.click("INBOX]");
    ui.shows("Account  (•) job 95%  ( ) me  [A NEXT]");
    ui.shows("!! job has used 95% of its 5h limit");
    ui.hides("( ) sc");
    ui.click("[Y APPROVE]");
    ui.shows("●  one job");
    let saved = |name: &str| {
        let store = Store::load(&home, &home.join(".mandor")).unwrap();
        let workers = store.workers("alfa");
        let found = workers.into_iter().find(|w| w.name == name).unwrap();
        (found.account, found.session_id)
    };
    assert_eq!(saved("one").0, "job", "not switched by itself");

    let task = ["worker", "new", "--project", "shop", "--name", "two"];
    let task = [
        &task[..],
        &["--account", "job", "--issue", "none", "--task", "x"],
    ]
    .concat();
    assert!(ask(&mut ui, &task).ok);
    ui.click("INBOX]");
    ui.click("[A NEXT]");
    ui.shows("( ) job 95%  (•) me");
    ui.hides("!! job");
    ui.click("( ) job");
    ui.shows("(•) job 95%  ( ) me");
    ui.click("( ) me");
    ui.click("[ESC LATER]");
    approve(&mut ui);
    ui.shows("●  two me");
    let (account, id) = saved("two");
    assert_eq!(account, "me");
    // News from a worker is recorded for its own account.
    assert!(ask(&mut ui, &["limits", &id, &used(12)]).ok);
    ui.shows("5h  12%");
    ui.shows("5h  95%");
}
