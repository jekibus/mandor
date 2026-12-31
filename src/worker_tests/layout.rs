//! Tests the session tabs and the Inbox list in the left column.

use std::fs;

use crossterm::event::{Event, KeyCode};

use super::{approve, ask, propose, send, setup};
use crate::tests::wait;

#[test]
fn inbox_list_opens_the_clicked_proposal() {
    let (mut ui, _) = setup();
    // It is explained while it is empty, and clicking it does nothing.
    ui.shows(" INBOX ──");
    ui.click("Questions and approvals");
    ui.hides("INBOX (");
    propose(&mut ui, "one");
    propose(&mut ui, "two");
    ui.shows("INBOX (2)");
    ui.click("new worker two");
    ui.shows("Inbox (2): new worker");
    ui.shows("Worker   two");
    ui.click("[ESC LATER]");
    ui.click("[OPEN]");
    ui.shows("Inbox: 2 waiting");
    ui.shows("new worker  one  shop · do this");
    ui.click("new worker  two ");
    ui.shows("Worker   two");
    ui.click("[R REJECT]");
    // Back to the list, which now has one left.
    ui.shows("Inbox: 1 waiting");
    ui.click("[ESC CLOSE]");
    ui.shows("INBOX (1)");
    ui.shows("new worker one");
    ui.hides("new worker two");
}

#[test]
fn commits_of_one_worker_stay_in_order() {
    let (mut ui, home) = setup();
    propose(&mut ui, "one");
    approve(&mut ui);
    ui.shows("●  one job");
    let tree = home.join(".mandor/worktrees/shop/one");
    for name in ["a", "b"] {
        fs::write(tree.join(name), "text\n").unwrap();
        let args = ["worker", "commit", "one", "--file", name, "--message", name];
        let reply = ask(&mut ui, &args);
        assert!(reply.ok, "{}", reply.text);
    }
    propose(&mut ui, "two");
    ui.shows("INBOX (3)");
    ui.click("new worker two");
    ui.click("[ESC LATER]");
    // The last line is the second commit, but the first must be decided first.
    ui.click_below("commit one", "commit one");
    ui.shows("diff --git a/a b/a");
    ui.click("[ESC LATER]");
    ui.shows("INBOX (3)");
}

#[test]
fn questions_wait_in_the_inbox_until_answered() {
    let (mut ui, _) = setup();
    propose(&mut ui, "one");
    approve(&mut ui);
    ui.shows("●  one job");
    ui.click("●  one job");
    ui.shows("❯");
    // The leader asks: its dialog uses "❯" and a normal space.
    ui.click("●  alfa job");
    ui.app.handle(Event::Paste("❯ 1. Black\n".into()));
    ui.shows("❯ 1. Black");
    ask(&mut ui, &["hook", "", "Notification", ""]);
    propose(&mut ui, "two");
    ui.shows("INBOX (2)");
    ui.click("●  one job");
    ui.click("question alfa job");
    ui.shows("❯ 1. Black");
    // Pressing arrows or clicking does not answer it yet.
    ui.app.handle(Event::Key(KeyCode::Down.into()));
    ui.click("❯ 1. Black");
    ui.shows("question alfa job");
    // Already in the session that asks, so F6 goes on to the proposal.
    ui.click("INBOX]");
    ui.shows("Worker   two");
    ui.click("[ESC LATER]");
    ui.click("●  one job");
    ui.click("INBOX]");
    ui.shows("❯ 1. Black");
    // Answered: its input box appears again.
    ui.app.handle(Event::Paste("❯\u{a0}\n".into()));
    ui.shows("INBOX (1)");
    ui.hides("question alfa");
}

#[test]
fn dialog_lists_one_line_per_item() {
    let (mut ui, _) = setup();
    let rule = "─".repeat(30);
    let ask_color = format!("{rule}\nAsk · Colour\nPick colour?\n❯ 1. Black\n2. White\n");
    ui.app.handle(Event::Paste(ask_color));
    ui.shows("❯ 1. Black");
    ask(&mut ui, &["hook", "", "Notification", "needs an answer"]);
    propose(&mut ui, "one");
    propose(&mut ui, "two");
    ui.click("[OPEN]");
    ui.shows("question    alfa job  Pick colour? ");
    ui.shows("new worker  one       shop · do this");
    ui.shows("just now");
    ui.app.handle(Event::Key(KeyCode::Down.into()));
    ui.app.handle(Event::Key(KeyCode::Down.into()));
    ui.app.handle(Event::Key(KeyCode::Enter.into()));
    ui.shows("Worker   two");
    ui.click("[R REJECT]");
    ui.shows("Inbox: 2 waiting");
    ui.click("new worker  one");
    ui.click("[R REJECT]");
    ui.click("question  alfa");
    ui.hides("Inbox: ");
    ui.shows("❯ 1. Black");
}

#[test]
fn closes_open_sessions_after_asking() {
    let (mut ui, _) = setup();
    propose(&mut ui, "one");
    approve(&mut ui);
    ui.shows("●  one job");
    ui.click_below("●  alfa", "[CLOSE]");
    ui.shows("Close alfa job?");
    ui.shows("Workers that keep running: 1.");
    ui.click("[ESC CANCEL]");
    ui.shows("●  alfa job");
    // Pick up the news about the approval first.
    assert!(ask(&mut ui, &["worker", "wait"]).text.contains("approved"));
    let news = send(&mut ui, &["worker", "wait"]);
    ui.click_below("●  alfa", "[CLOSE]");
    ui.click("[Y CLOSE]");
    ui.shows("○  alfa");
    ui.shows("●  one job");

    // The worker goes on, and its news is kept for the leader.
    let list = ask(&mut ui, &["worker", "list"]).text;
    assert!(!list.contains("stopped"), "{list}");
    ui.click_below("●  one", "[CLOSE]");
    ui.shows("[F7 WORKER].");
    ui.click("[Y CLOSE]");
    ui.hides("●  one");
    assert!(news.try_recv().is_err(), "the old request is gone");
    let news = ask(&mut ui, &["worker", "wait"]).text;
    assert!(news.contains("closed this session"), "{news}");
    assert!(ask(&mut ui, &["worker", "list"]).text.contains("stopped"));
    ui.click("○  alfa");
    ui.shows("●  alfa job");
}

#[test]
fn shows_a_button_while_claude_has_a_plan() {
    let (mut ui, _) = setup();
    ui.hides("[SHOW PLAN]");
    let line = "─".repeat(30);
    // The terminal echoes the text and then `cat` repeats it. Only after both is the screen final.
    let screen = |ui: &mut crate::ui_tests::Ui, input: &str, mark: &str| {
        let text = format!("❯\u{a0}{input}\n{line}\nauto mode on · → for plan {mark}\n");
        ui.app.handle(Event::Paste(text));
        wait(mark, || ui.screen().matches(mark).count() == 2);
    };
    screen(&mut ui, "", "first");
    ui.shows("[SHOW PLAN] [SPLIT]");
    ui.click("[SHOW PLAN]");
    // The right arrow, as echoed by the terminal.
    ui.shows("^[");
    // Not while a text is being written, where the arrow only moves the cursor.
    ui.app.handle(Event::Paste("\n".into()));
    screen(&mut ui, "draft", "second");
    ui.hides("[SHOW PLAN]");
}

#[test]
fn workers_hang_below_their_leader() {
    let (mut ui, _) = setup();
    for name in ["one", "two"] {
        propose(&mut ui, name);
        approve(&mut ui);
        ui.shows(&format!("●  {name} job"));
    }
    ui.shows(" ├─ ●  one job");
    ui.shows(" └─ ●  two job");
    let screen = ui.screen();
    let lines: Vec<_> = screen.lines().skip(1).take(9).collect();
    let starts = [
        " ●  alfa",
        " │",
        " │",
        " ├─ ●  one",
        " │",
        " │",
        " └─ ●  two",
    ];
    for (line, start) in lines.iter().zip(starts) {
        assert!(line[1..].starts_with(start), "{start}:\n{screen}");
    }
    // A leader that is opened again returns to the top, and the open session stays the same.
    ui.click("●  two");
    ui.click_below("●  alfa", "[CLOSE]");
    ui.click("[Y CLOSE]");
    ui.shows("○  alfa");
    ui.hides("─ ●");
    ui.click("○  alfa");
    ui.shows(" ├─ ●  one job");
    let screen = ui.screen();
    assert!(screen.lines().nth(1).unwrap().contains("●  alfa job"));
}

#[test]
fn working_sessions_stand_out() {
    let (mut ui, _) = setup();
    let title = |sign: &str| Event::Paste(format!("\u{1b}]0;{sign} Task\u{7}\n"));
    ui.app.handle(title("◐"));
    ui.shows("WORKING");
    ui.hides("●  alfa job");
    ui.app.handle(title("✳"));
    ui.shows("●  alfa job");
    ui.hides("WORKING");
}

#[test]
fn bottom_row_sums_up_all_sessions() {
    let (mut ui, home) = setup();
    ui.size(180, 24);
    propose(&mut ui, "one");
    approve(&mut ui);
    ui.shows("●  one job");
    let store = crate::store::Store::load(&home, &home.join(".mandor")).unwrap();
    let id = store.workers("alfa")[0].session_id.clone();
    // The leader is being viewed, so its own answer is not news.
    ask(&mut ui, &["hook", "", "Stop", "text"]);
    ui.hides("alfa finished");
    ui.app.handle(Event::Paste("\u{1b}]0;◐ Task\u{7}\n".into()));
    ui.shows("1 working");
    ask(&mut ui, &["hook", &id, "Stop", "text"]);
    ui.shows("1 working · one finished just now");
    ui.click("one finished");
    ui.shows("[WORKER]");
    ui.click("1 working");
    ui.shows("[MANDOR]");
    ask(&mut ui, &["hook", &id, "StopFailure", "text"]);
    ui.shows("1 needs answer · one stopped by an error just now");
    ui.click("1 needs answer");
    ui.shows("[WORKER]");
    // The buttons matter more on a narrow screen.
    ui.size(122, 24);
    ui.hides("stopped by an error");
    ui.shows("[AWAKE]");
    drop(ui);

    // Mandor is opened again: the news is still there, and opens the worker.
    let mut ui = crate::ui_tests::Ui::empty(&home);
    ui.app.close_popup();
    ui.size(180, 24);
    ui.click("○  alfa");
    ui.shows("1 waiting · one stopped by an error");
    ui.click("one stopped by an error");
    ui.shows("[WORKER]");
    ui.shows("2 waiting · one");
    ui.click("2 waiting");
    ui.shows("[MANDOR]");
}
