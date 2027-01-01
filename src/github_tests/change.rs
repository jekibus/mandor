//! Tests proposing changes on GitHub and approving them, one by one and together.

use std::fs;

use super::{ask, setup};
use crate::github::Planned;

#[test]
fn github_changes_only_after_approval() {
    let (mut ui, home) = setup();
    // Record it in the project folder, not on GitHub.
    ui.app.github.source.plan = |_, change| {
        Ok(Planned {
            change: change.clone(),
            repo: "me/shop".into(),
            label: format!("#{} Colour", change.number),
            note: "Repo     me/shop".into(),
            text: format!("{}\n- old line\n+ new line", crate::github::LINES),
            before: Default::default(),
        })
    };
    ui.app.github.source.apply = |project, planned| {
        let file = project.join(planned.change.name());
        fs::write(file, planned.change.number.to_string())?;
        Ok("Saved".into())
    };
    let made = |name: &str| home.join("shop").join(name).exists();
    let edit = ["issue", "edit", "7", "--project", "shop", "--body", "x"];
    let reply = ask(&mut ui, &edit);
    assert!(reply.ok && reply.text.contains("Nothing is changed yet"));
    assert!(!ask(&mut ui, &edit).ok, "the same one is already waiting");
    ui.click("INBOX]");
    ui.shows("edit issue");
    ui.shows("+ new line");
    ui.click("[R REJECT]");
    assert!(ask(&mut ui, &["worker", "wait"]).text.contains("rejected"));
    assert!(!made("edit issue"));

    assert!(ask(&mut ui, &edit).ok);
    let close = ["issue", "close", "12", "--project", "shop"];
    assert!(ask(&mut ui, &close).ok);
    let release = [
        "release",
        "new",
        "v1",
        "--project",
        "shop",
        "--target",
        "main",
        "--body",
        "x",
    ];
    assert!(ask(&mut ui, &release).ok);
    let pr = "pr new --project shop --from dev --to main --title x --body x";
    let pr: Vec<_> = pr.split(' ').collect();
    assert!(ask(&mut ui, &pr).ok);
    ui.click("[OPEN]");
    ui.click("[A APPROVE ALL]");
    ui.shows("Approve these 2?");
    ui.shows("Not included, to decide one by one: 2.");
    ui.click("[Y APPROVE 2]");
    let mut news = String::new();
    while !(news.contains("(edit issue) approved") && news.contains("(close issue) approved")) {
        news += &ask(&mut ui, &["worker", "wait"]).text;
    }
    assert!(made("edit issue") && made("close issue") && !made("new release"));
    assert!(!made("new PR"));

    let other = ["issue", "close", "3", "--project", "other"];
    assert!(!ask(&mut ui, &other).ok, "not a project of this leader");
}
