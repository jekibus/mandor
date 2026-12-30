//! Tests the GITHUB tab while a worker is open.

use super::{ask, setup};
use crate::worker::git;

#[test]
fn github_stays_available_in_a_worker() {
    let (mut ui, home) = setup();
    let depot = home.join("depot");
    git(&depot, &["init", "-q", "-b", "main"]).unwrap();
    let user = [
        "-c",
        "user.name=test",
        "-c",
        "user.email=test@example.invalid",
    ];
    let first = ["commit", "-q", "--allow-empty", "-m", "first"];
    git(&depot, &[&user[..], &first].concat()).unwrap();
    let new = "worker new --project depot --name one --issue 7 --issue-project shop --task x";
    let new: Vec<_> = new.split(' ').collect();
    assert!(ask(&mut ui, &new).ok);
    ui.click("INBOX]");
    ui.click("[Y ");
    ui.shows("●  one job");

    ui.click("●  one");
    ui.shows("[GITHUB]─[DETAILS]");
    ui.shows("[ISSUES 2] [PRS]");
    ui.click("[DETAILS]");
    ui.shows("BRANCH");
    ui.hides("[ISSUES 2]");
    ui.click("[GITHUB]");
    // The request goes to the leader, which is then shown.
    ui.click("[ ] #12");
    ui.click("[PLAN 1]");
    ui.shows("2. Read each one with");
    ui.shows("[~] #12");
}
