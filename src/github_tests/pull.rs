//! Tests `[NEW PR]`: pick the branches, change the text, and create it.

use std::fs;
use std::path::{Path, PathBuf};

use crossterm::event::{Event, KeyCode};

use super::setup;
use crate::ui_tests::Ui;
use crate::worker::git;

fn run(dir: &Path, args: &[&str]) -> String {
    let user = ["-c", "user.name=test", "-c", "user.email=t@example.invalid"];
    git(dir, &[&user[..], args].concat()).unwrap()
}

/// "shop" is on branch "feat" with one commit that is not pushed. PRs are only written to a file.
fn setup_git() -> (Ui, PathBuf, PathBuf) {
    let (mut ui, home) = setup();
    let shop = home.join("shop");
    run(&home, &["init", "-q", "--bare", "-b", "dev", "remote"]);
    run(&shop, &["init", "-q", "-b", "dev"]);
    run(&shop, &["remote", "add", "origin", "../remote"]);
    run(&shop, &["commit", "-q", "--allow-empty", "-m", "first"]);
    run(&shop, &["push", "-q", "origin", "dev", "dev:main"]);
    run(&shop, &["switch", "-q", "-c", "feat"]);
    fs::write(shop.join("a.txt"), "a\n").unwrap();
    run(&shop, &["add", "a.txt"]);
    run(&shop, &["commit", "-q", "-m", "feat: login"]);
    ui.app.github.source.existing = |_, from, to| Ok((from == "dev" && to == "main").then_some(9));
    ui.app.github.source.open = |project, pr| {
        fs::write(project.join("../created"), format!("{pr:?}"))?;
        Ok("https://example.invalid/pull/30".into())
    };
    ui.click("[PRS]");
    ui.shows("[FIND] [REFRESH]");
    (ui, home, shop)
}

#[test]
fn creates_a_pr_after_pushing_the_branch() {
    let (mut ui, home, _) = setup_git();
    let created = home.join("created");
    ui.click("[NEW PR]");
    ui.shows("1 commit, 1 file. No conflicts.");
    ui.shows("From   [feat ▾]");
    ui.shows("To     [dev ▾]");
    ui.shows("Title  feat: login");
    ui.shows("1 commit not on GitHub yet, will be pushed.");
    ui.click("[ESC CANCEL]");
    assert!(!created.exists());
    assert!(!run(&home.join("remote"), &["branch"]).contains("feat"));

    ui.click("[NEW PR]");
    ui.click_when("[dev ▾]");
    ui.shows("Pick a branch");
    ui.click_when(" main    ");
    ui.shows("To     [main ▾]");
    ui.shows("No conflicts.");
    // Typed at the start of the title, which a new comparison keeps.
    ui.app.handle(Event::Paste("My\n".into()));
    ui.shows("Title  My");
    ui.click("[main ▾]");
    ui.click_when(" dev    ");
    ui.shows("To     [dev ▾]");
    ui.shows("No conflicts.");
    ui.shows("Title  My");
    ui.click("[ ] DRAFT");
    ui.click("[^S PUSH + CREATE]");
    ui.shows("PR created");
    ui.shows("https://example.invalid/pull/30");
    let text = fs::read_to_string(created).unwrap();
    assert!(text.contains(r#"from: "feat", to: "dev""#), "{text}");
    assert!(text.contains("feat: login") && text.contains("draft: true"));
    assert!(run(&home.join("remote"), &["branch"]).contains("feat"));
    ui.click("[ESC CLOSE]");
    ui.shows("[NEW PR]");
}

#[test]
fn explains_why_a_pr_is_not_possible() {
    let (mut ui, home, _) = setup_git();
    ui.click("[NEW PR]");
    ui.click_when("[feat ▾]");
    ui.click_when(" dev    ");
    ui.shows("Pick two different branches.");
    ui.click("[^S CREATE]");
    ui.shows("To     [dev ▾]");
    assert!(!home.join("created").exists());
    ui.app.handle(Event::Key(KeyCode::Esc.into()));

    ui.click("( ) depot");
    ui.click("[NEW PR]");
    ui.shows("Cannot create a PR");
    ui.click("[ESC CLOSE]");
}

#[test]
fn a_failed_pr_keeps_the_text() {
    let (mut ui, home, shop) = setup_git();
    ui.app.github.source.open = |_, _| anyhow::bail!("no access");
    ui.click("[NEW PR]");
    ui.shows("No conflicts.");
    ui.app.handle(Event::Paste("My ".into()));
    ui.click("[^S PUSH + CREATE]");
    ui.shows("but the PR was not created");
    ui.click("[ESC CLOSE]");
    ui.shows("Title  My feat: login");
    // Already pushed, so only the PR is left to do.
    ui.shows("[^S CREATE]");
    ui.app.github.source.existing = |_, _, _| Ok(Some(9));
    ui.app.handle(Event::Key(KeyCode::Esc.into()));
    ui.click("[NEW PR]");
    ui.shows("PR #9 from feat to dev is already open.");
    ui.app.handle(Event::Key(KeyCode::Esc.into()));

    // Somebody else pushed: refused, and nothing is overwritten.
    run(&shop, &["commit", "-q", "--amend", "-m", "other"]);
    ui.click("[NEW PR]");
    ui.shows("only on GitHub");
    let log = run(&home.join("remote"), &["log", "--format=%s", "feat"]);
    assert!(log.contains("feat: login"), "{log}");
}
