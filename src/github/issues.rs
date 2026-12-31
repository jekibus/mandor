//! List of open issues, with their status on the project board.

use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;

use super::{Item, LIMIT, Tone, gh};
use crate::panel::JOIN;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Issue {
    number: u64,
    title: String,
    /// Empty if the issue is not on a board.
    #[serde(default)]
    project_items: Vec<Card>,
    #[serde(default)]
    assignees: Vec<User>,
}

#[derive(Debug, Deserialize)]
struct User {
    login: String,
}

#[derive(Debug, Deserialize)]
struct Card {
    status: Option<Status>,
}

#[derive(Debug, Deserialize)]
struct Status {
    #[serde(default)]
    name: String,
}

/// Run `gh` with the board status. A login without access to boards still gets the rest.
pub fn with_board(fields: &str, run: impl Fn(&str) -> Result<String>) -> Result<String> {
    match run(&format!("{fields},projectItems")) {
        Err(e) if format!("{e:#}").contains("project") => run(fields),
        result => result,
    }
}

pub fn list(project: &Path) -> Result<Vec<Item>> {
    let limit = LIMIT.to_string();
    let run = |fields: &str| {
        let args = ["issue", "list", "--limit", &limit, "--json", fields];
        gh(project, &args, "")
    };
    parse(&with_board("number,title,assignees", run)?, &me(project))
}

/// Read from the settings of `gh`, without the internet. Empty if it does not know.
fn me(project: &Path) -> String {
    let args = ["config", "get", "user", "--host", "github.com"];
    gh(project, &args, "").unwrap_or_default()
}

/// Every board has its own names, so only the common ones get a colour.
fn tone(name: &str) -> Tone {
    let name = name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    if has(&["block"]) {
        Tone::Bad
    } else if has(&["wip", "progress", "review", "doing"]) {
        Tone::Wait
    } else if has(&["done"]) {
        Tone::Good
    } else {
        Tone::Plain
    }
}

/// `me`: the login of the user.
fn parse(text: &str, me: &str) -> Result<Vec<Item>> {
    let issues: Vec<Issue> =
        serde_json::from_str(text).context("cannot read the answer from gh")?;
    let item = |issue: Issue| {
        let cards = issue.project_items.into_iter();
        let mut names: Vec<String> = cards.filter_map(|c| c.status).map(|s| s.name).collect();
        names.retain(|n| !n.is_empty());
        names.dedup();
        let text = names.join(JOIN);
        let mut who: Vec<_> = issue.assignees.into_iter().map(|u| u.login).collect();
        who.sort_by_key(|login| !login.eq_ignore_ascii_case(me));
        Item {
            number: issue.number,
            title: issue.title,
            status: (!text.is_empty()).then(|| (text.clone(), tone(&text))),
            branch: None,
            who,
        }
    };
    Ok(issues.into_iter().map(item).collect())
}

#[cfg(test)]
mod tests {
    use anyhow::bail;

    use super::*;

    #[test]
    fn reads_status_from_boards() {
        let text = r#"[
            {"number": 1, "title": "a", "projectItems": [{"status": {"optionId": "x", "name": "WIP"}, "title": "Board"}]},
            {"number": 2, "title": "b", "projectItems": [{"status": {"name": "Todo"}}, {"status": {"name": "Todo"}}]},
            {"number": 3, "title": "c", "projectItems": [{"status": null}, {"status": {"name": ""}}]},
            {"number": 4, "title": "d", "assignees": [{"login": "ana", "name": "Ana"}, {"login": "Bo"}]}]"#;
        let all = parse(text, "bo").unwrap();
        assert_eq!(all[3].who, ["Bo", "ana"], "the user first");
        assert!(all[0].who.is_empty());
        let found: Vec<_> = all.into_iter().map(|i| i.status).collect();
        let want = |name: &str, tone| Some((name.to_string(), tone));
        assert_eq!(
            found,
            [
                want("WIP", Tone::Wait),
                want("Todo", Tone::Plain),
                None,
                None
            ]
        );
        assert_eq!(tone("Done Dev"), Tone::Good);
    }

    #[test]
    fn works_without_access_to_boards() {
        let run = |fields: &str| match fields.contains("projectItems") {
            true => bail!("your token is missing the scope read:project"),
            false => Ok(fields.to_string()),
        };
        assert_eq!(with_board("number,title", run).unwrap(), "number,title");
        assert!(with_board("number", |_| bail!("offline")).is_err());
    }
}
