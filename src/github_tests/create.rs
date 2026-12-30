//! Tests proposing a new issue and creating it after approval.

use std::fs;

use super::{ask, setup};
use crate::github::Ready;

const NEW: [&str; 11] = [
    "issue",
    "new",
    "--project",
    "shop",
    "--title",
    "Wrong sum",
    "--label",
    "fix",
    "--body",
    "The sum is wrong.",
    "--assign",
];

#[test]
fn an_issue_is_created_only_after_approval() {
    let (mut ui, home) = setup();
    // Record it in the project folder, not on GitHub.
    ui.app.github.source.prepare = |_, draft| {
        Ok(Ready {
            draft: draft.clone(),
            repo: "me/shop".into(),
            url: "https://example.invalid/me/shop".into(),
            column: None,
        })
    };
    ui.app.github.source.create = |project, ready| {
        fs::write(project.join("created"), &ready.draft.title)?;
        Ok("Issue created: 31".into())
    };
    let created = home.join("shop/created");
    let new = [&NEW[..], &["me"]].concat();

    let reply = ask(&mut ui, &new);
    assert!(reply.ok && reply.text.contains("does not exist yet"));
    assert!(!ask(&mut ui, &new).ok, "the same one is already waiting");
    ui.shows("new issue Wrong sum");
    ui.click("INBOX]");
    ui.shows("Repo     me/shop");
    ui.shows("Assigned you");
    ui.shows("The sum is wrong.");
    ui.click("[R REJECT]");
    assert!(ask(&mut ui, &["worker", "wait"]).text.contains("rejected"));
    assert!(!created.exists());

    assert!(ask(&mut ui, &new).ok);
    ui.click("INBOX]");
    ui.click("[Y APPROVE]");
    let news = ask(&mut ui, &["worker", "wait"]).text;
    assert!(
        news.contains("(new issue) approved. Issue created: 31"),
        "{news}"
    );
    assert_eq!(fs::read_to_string(created).unwrap(), "Wrong sum");

    let mut other = new.clone();
    other[3] = "other";
    assert!(!ask(&mut ui, &other).ok, "not a project of this leader");
}
