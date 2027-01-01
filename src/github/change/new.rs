//! A new PR between two branches on GitHub, such as dev to main, that a leader proposes.

use std::path::Path;

use anyhow::{Result, bail};
use serde_json::{Value, json};

use super::{Act, Before, Call, Change, Planned};
use crate::github::pull::{self, Compare, NewPr};
use crate::language::{say, t};

/// Compares the newest branches on GitHub. Commits that are only on this computer are left out.
pub fn plan(project: &Path, repo: String, change: &Change, pr: &NewPr) -> Result<Planned> {
    let found = pull::compare_remote(project, &pr.from, &pr.to)?;
    if let Some(n) = pull::existing(project, &pr.from, &pr.to)? {
        bail!("PR #{n} from {} to {} is already open", pr.from, pr.to);
    }
    Ok(describe(repo, change, pr, &found))
}

/// What the user reads before approving.
pub fn describe(repo: String, change: &Change, pr: &NewPr, found: &Compare) -> Planned {
    let state = if pr.draft {
        "draft"
    } else {
        t("ready for review")
    };
    let mut note = say!(
        "Repo     {}\nFrom     {}\nTo       {}\nContent  {} commits, {} files\nPR       {}",
        repo,
        pr.from,
        pr.to,
        found.commits,
        found.files,
        state
    );
    match &found.conflicts {
        Some(files) if files.is_empty() => note += t("\nConflict none"),
        Some(files) => note += &say!("\n!! CONFLICTS in {}", files.join(", ")),
        None => {}
    }
    Planned {
        label: format!("{} to {}", pr.from, pr.to),
        change: change.clone(),
        repo,
        note,
        text: say!(
            "{}\n\n{}\n\n━━ Commits ━━\n{}",
            pr.title,
            pr.body,
            found.list
        ),
        before: Before {
            head: found.head.clone(),
            ..Before::default()
        },
    }
}

pub fn apply(call: Call, planned: &Planned, pr: &NewPr) -> Result<String> {
    let repo = &planned.repo;
    let from = pr.from.replace('+', "%2B");
    let now = call("GET", &format!("repos/{repo}/git/ref/heads/{from}"), None)?;
    if now["object"]["sha"] != planned.before.head.as_str() {
        bail!(
            "{} has other commits than when this was proposed, so no PR was created. \
Propose it again if it still makes sense",
            pr.from
        );
    }
    let body = json!({
        "title": pr.title, "body": pr.body, "head": pr.from, "base": pr.to, "draft": pr.draft,
    });
    let made = call("POST", &format!("repos/{repo}/pulls"), Some(body))?;
    let url = made["html_url"].as_str().unwrap_or_default();
    Ok(format!("PR created: {url}"))
}

/// A branch name that can be part of an address.
pub fn branch(name: String) -> Result<String> {
    let safe = |c: char| c.is_ascii_alphanumeric() || "._-/+".contains(c);
    if name.starts_with(['-', '/']) || !name.chars().all(safe) || name.contains("..") {
        bail!("\"{name}\" is not a branch on GitHub");
    }
    Ok(name)
}

/// The change for `mandor pr new`.
pub fn change(pr: NewPr) -> Change {
    Change {
        kind: crate::github::Kind::Prs,
        number: 0,
        act: Act::New(pr),
    }
}

/// Owner and name of the project's repository.
pub fn repo(call: Call) -> Result<String> {
    match call("GET", "repos/{owner}/{repo}", None)?["full_name"].take() {
        Value::String(name) if !name.is_empty() => Ok(name),
        _ => bail!("cannot read the repository from gh"),
    }
}
