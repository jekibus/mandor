//! Tests switching accounts: nothing moves before the user approves.

use std::fs;
use std::path::{Path, PathBuf};

use super::{approve, ask, propose, setup_with};
use crate::app::leader_as_worker;
use crate::store::Store;
use crate::tests::wait;
use crate::text::now;
use crate::ui_tests::Ui;

const TALK: &str = "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"hello\"}}\n{\"type\":\"assistant\",\"message\":{\"role\":\"assistant\",\"content\":\"yes\"}}\n";

fn used(percent: u8) -> String {
    let reset = now() + 7200;
    format!(
        r#"{{"rate_limits":{{"five_hour":{{"used_percentage":{percent},"resets_at":{reset}}}}}}}"#
    )
}

fn folder(home: &Path, account: &str, cwd: &Path) -> PathBuf {
    let cwd = cwd.canonicalize().unwrap();
    let safe = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
    let name: String = cwd.to_string_lossy().chars().map(safe).collect();
    home.join(format!(".claude-{account}/projects")).join(name)
}

/// Worker "one" on the job account, which already has a conversation.
fn worker(ui: &mut Ui, home: &Path) -> (String, PathBuf) {
    propose(ui, "one");
    approve(ui);
    ui.shows("●  one job");
    let store = Store::load(home, &home.join(".mandor")).unwrap();
    let id = store.workers("alfa")[0].session_id.clone();
    let cwd = home.join(".mandor/worktrees/shop/one");
    let old = folder(home, "job", &cwd);
    fs::create_dir_all(old.join(&id)).unwrap();
    fs::write(old.join(format!("{id}.jsonl")), TALK).unwrap();
    fs::write(old.join(&id).join("result.txt"), "long").unwrap();
    (id, cwd)
}

/// The button does not open anything if there is no proposal.
fn inbox_is_empty(ui: &mut Ui) {
    ui.click("INBOX]");
    ui.hides("Inbox (");
}

fn account(home: &Path) -> String {
    let store = Store::load(home, &home.join(".mandor")).unwrap();
    store.workers("alfa")[0].account.clone()
}

#[test]
fn worker_moves_only_after_approval() {
    // "sc" is on the laptop, but not checked for this project.
    let (mut ui, home) = setup_with(&["job", "me", "sc"], &["job", "me"]);
    let (id, cwd) = worker(&mut ui, &home);
    // A short server throttle, while there is plenty of limit left.
    ask(&mut ui, &["limits", &id, &used(20)]);
    ask(&mut ui, &["hook", &id, "StopFailure", "rate_limit: 429"]);
    inbox_is_empty(&mut ui);
    ask(&mut ui, &["limits", &id, &used(100)]);
    ask(&mut ui, &["hook", &id, "StopFailure", "server_error: 500"]);
    inbox_is_empty(&mut ui);

    let fail = ["hook", &id, "StopFailure", "rate_limit: limit reached"];
    ask(&mut ui, &fail);
    ask(&mut ui, &fail);
    ui.click("INBOX]");
    ui.shows("Inbox (1): switch account");
    ui.shows("Account  (•) me");
    ui.hides(") sc");
    ui.shows("stopped because account job reached its limit");
    let new = folder(&home, "me", &cwd);
    assert!(!new.exists() && account(&home) == "job");
    ui.click("[R REJECT]");
    ui.shows("●  one job");
    assert!(!new.exists() && account(&home) == "job");

    ask(&mut ui, &fail);
    approve(&mut ui);
    ui.shows("●  one me");
    assert_eq!(account(&home), "me");
    let file = format!("{id}.jsonl");
    assert_eq!(fs::read_to_string(new.join(&file)).unwrap(), TALK);
    assert!(new.join(&id).join("result.txt").is_file());
    assert!(folder(&home, "job", &cwd).join(&file).is_file());
}

#[test]
fn worker_without_another_account_is_not_offered_a_switch() {
    let (mut ui, home) = setup_with(&["job", "me"], &["job"]);
    let (id, _) = worker(&mut ui, &home);
    ask(&mut ui, &["limits", &id, &used(100)]);
    ask(&mut ui, &["hook", &id, "StopFailure", "rate_limit: x"]);
    inbox_is_empty(&mut ui);
    ui.click("[INFO]");
    ui.click("[2 SWITCH]");
    ui.click("( ) me");
    ui.shows("one stays: not checked for its project.");
    ui.click("[Y MOVE]");
    ui.shows("Move to another account");
    assert_eq!(account(&home), "job");
}

#[test]
fn leader_moves_only_after_the_user_agrees() {
    let (mut ui, home) = setup_with(&["job", "me", "sc"], &["job", "me"]);
    let cwd = home.join(".mandor/leaders/alfa");
    let old = folder(&home, "job", &cwd);
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("a.jsonl"), TALK).unwrap();
    let saved = || {
        let store = Store::load(&home, &home.join(".mandor")).unwrap();
        store.leader_account("alfa").unwrap()
    };
    ui.click("[INFO]");
    ui.click("[1 SWITCH]");
    ui.shows("alfa now uses job");
    // An account without that project may be chosen, but the user is told.
    ui.click("( ) sc");
    ui.shows("!! sc is not checked for project shop");
    ui.click("( ) me");
    ui.hides("!! sc");
    assert_eq!(saved(), "job");
    ui.click("[Y MOVE]");
    ui.shows("●  alfa me");
    assert_eq!(saved(), "me");
    let new = folder(&home, "me", &cwd).join("a.jsonl");
    wait("copy", || new.is_file());
}

#[test]
fn moved_leader_still_reads_its_old_project_memory() {
    let (_, home) = setup_with(&["job", "me"], &["job", "me"]);
    let memory = |account: &str| folder(&home, account, &home.join("shop")).join("memory");
    let old = memory("job");
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join("MEMORY.md"), "never merge PR").unwrap();
    let mut store = Store::load(&home, &home.join(".mandor")).unwrap();
    store.link = Some(crate::worker::Link::new(Path::new("/s")).unwrap());
    let mut moved_to = |account: &str| {
        let mut w = leader_as_worker("alfa");
        w.account = account.into();
        store.set_account(&w).unwrap();
        let args = store.resume_leader("alfa").unwrap().args;
        let at = args.iter().position(|a| a == "--settings").unwrap();
        let guide = args
            .iter()
            .any(|a| a.contains(&format!("- {}\n", old.display())));
        (args[at + 1].clone(), guide)
    };
    let read = format!("Read(/{}/**)", old.display());
    let edit = format!("Edit(/{}/**)", old.display());
    let (settings, listed) = moved_to("me");
    assert!(listed && settings.contains(&read) && settings.contains(&edit));
    assert!(!memory("me").exists(), "not copied");
    // Back to the original account: the memory is its own again, so it may be changed.
    let (settings, listed) = moved_to("job");
    assert!(listed && settings.contains(&read) && !settings.contains(&edit));
}

#[test]
fn leader_reads_the_memory_of_every_checked_account() {
    let (_, home) = setup_with(&["job", "me", "sc"], &["job", "me"]);
    let memory = |account: &str| folder(&home, account, &home.join("shop")).join("memory");
    for account in ["job", "me", "sc"] {
        fs::create_dir_all(memory(account)).unwrap();
        fs::write(memory(account).join("MEMORY.md"), account).unwrap();
    }
    let mut store = Store::load(&home, &home.join(".mandor")).unwrap();
    store.link = Some(crate::worker::Link::new(Path::new("/s")).unwrap());
    let args = store.resume_leader("alfa").unwrap().args;
    let all = args.join("\n");
    let count = |text: String| all.matches(&text).count();
    let listed = |account: &str| count(format!("- {}\n", memory(account).display()));
    let locked = |account: &str| count(format!("Edit(/{}/**)", memory(account).display()));
    assert_eq!([listed("job"), locked("job")], [1, 0], "its own");
    assert_eq!([listed("me"), locked("me")], [1, 1], "only read");
    assert_eq!([listed("sc"), locked("sc")], [0, 0], "not checked");
}

#[test]
fn picked_folders_are_trusted_only_in_the_account_that_is_used() {
    let (mut ui, home) = setup_with(&["job", "me", "sc"], &["job", "me"]);
    let file = |account: &str| home.join(format!(".claude-{account}/.claude.json"));
    for account in ["job", "me", "sc"] {
        fs::write(file(account), "{}").unwrap();
    }
    let trusted = |account: &str| -> Vec<String> {
        let config = serde_json::from_slice(&fs::read(file(account)).unwrap()).unwrap();
        let serde_json::Value::Object(config) = config else {
            panic!("not an object");
        };
        let projects = config.get("projects").and_then(|p| p.as_object());
        projects.map_or(Vec::new(), |p| p.keys().cloned().collect())
    };
    let shop = home.join("shop").to_string_lossy().to_string();
    let leaders = home.join(".mandor/leaders").to_string_lossy().to_string();

    // A worker: the main folder of its project, not its worktree.
    let (id, _) = worker(&mut ui, &home);
    assert_eq!(trusted("job"), [shop.as_str()]);
    ask(&mut ui, &["limits", &id, &used(100)]);
    ask(&mut ui, &["hook", &id, "StopFailure", "rate_limit: x"]);
    assert!(trusted("me").is_empty());
    approve(&mut ui);
    ui.shows("●  one me");
    assert_eq!(trusted("me"), [shop.as_str()]);

    let mut store = Store::load(&home, &home.join(".mandor")).unwrap();
    store.resume_leader("alfa").unwrap();
    assert_eq!(trusted("job"), [shop, leaders]);
    assert!(trusted("sc").is_empty());
}
