//! Checks a change against GitHub, and writes what the user reads before approving.

use anyhow::{Context, Result, bail};
use serde_json::Value;

use super::diff::diff;
use super::{Act, Before, Call, Change, Edit, LINES, Planned, Release, Verdict};
use crate::github::Kind;

/// CI runs that can be started again.
const FAILED: [&str; 4] = ["failure", "timed_out", "cancelled", "startup_failure"];

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

pub fn names(list: &Value, key: &str) -> Vec<String> {
    let all = list.as_array().into_iter().flatten();
    all.map(|v| text(&v[key])).collect()
}

pub fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// The issue or PR now.
pub fn read(call: Call, repo: &str, change: &Change) -> Result<(Value, Before)> {
    let n = change.number;
    let item = call("GET", &format!("repos/{repo}/issues/{n}"), None)?;
    let is_pr = item["pull_request"].is_object();
    if is_pr != (change.kind == Kind::Prs) {
        bail!(
            "#{n} is {}",
            if is_pr {
                "a PR, use pr"
            } else {
                "an issue, use issue"
            }
        );
    }
    let mut before = Before {
        title: text(&item["title"]),
        body: text(&item["body"]),
        open: item["state"] == "open",
        ..Before::default()
    };
    if is_pr {
        let pr = call("GET", &format!("repos/{repo}/pulls/{n}"), None)?;
        before.head = text(&pr["head"]["sha"]);
        before.draft = pr["draft"] == true;
        if pr["merged"] == true && !matches!(change.act, Act::Edit(_) | Act::Comment(_)) {
            bail!("PR #{n} is already merged");
        }
    }
    if change.act == Act::Rerun {
        let path = format!(
            "repos/{repo}/actions/runs?per_page=100&head_sha={}",
            before.head
        );
        let runs = call("GET", &path, None)?;
        let runs = runs["workflow_runs"].as_array().into_iter().flatten();
        let failed = runs.filter(|r| FAILED.iter().any(|f| r["conclusion"] == *f));
        before.runs = failed.filter_map(|r| r["id"].as_u64()).collect();
        before.runs.sort_unstable();
    }
    Ok((item, before))
}

pub fn plan(call: Call, change: &Change) -> Result<Planned> {
    let repo = text(&call("GET", "repos/{owner}/{repo}", None)?["full_name"]);
    if repo.is_empty() {
        bail!("cannot read the repository from gh");
    }
    if let Act::Release(release) = &change.act {
        return plan_release(call, repo, change, release);
    }
    let mut change = change.clone();
    let (item, before) = read(call, &repo, &change)?;
    let n = change.number;
    let what = if change.kind == Kind::Prs {
        "PR"
    } else {
        "Issue"
    };
    let state = if before.open { "open" } else { "closed" };
    let mut note = format!("Repo     {repo}\n{what:<8} #{n} {} ({state})", before.title);
    let mut shown = String::new();
    match &mut change.act {
        Act::Edit(edit) => {
            let me = |list: &[String]| list.iter().any(|name| name == "me");
            if me(&edit.assign) || me(&edit.unassign) {
                let me = text(&call("GET", "user", None)?["login"]);
                let own = edit.assign.iter_mut().chain(&mut edit.unassign);
                own.filter(|name| *name == "me")
                    .for_each(|name| name.clone_from(&me));
            }
            check_names(call, &repo, &item, edit)?;
            note += &people(edit);
            shown = changed(&before, edit)?;
        }
        Act::Comment(body) => shown.clone_from(body),
        Act::Close(reason) => {
            if !before.open {
                bail!("#{n} is already closed");
            }
            if let Some(reason) = reason {
                note += &format!("\nReason   {}", reason.replace('_', " "));
            }
        }
        Act::Reopen if before.open => bail!("#{n} is already open"),
        Act::Draft(draft) if *draft == before.draft => {
            bail!(
                "PR #{n} already is {}",
                if *draft {
                    "a draft"
                } else {
                    "ready for review"
                }
            );
        }
        Act::Review(verdict, body) => {
            let own = same(
                &text(&item["user"]["login"]),
                &text(&call("GET", "user", None)?["login"]),
            );
            if own && *verdict != Verdict::Comment {
                bail!("GitHub only allows --verdict comment on the user's own PR");
            }
            note += &format!(
                "\nVerdict  {}",
                match verdict {
                    Verdict::Comment => "comment only",
                    Verdict::Approve =>
                        "APPROVE\n!! Others may be able to merge the PR after this.",
                    Verdict::Changes => "CHANGES REQUESTED, which can block the merge",
                }
            );
            shown.clone_from(body);
        }
        Act::Rerun => match before.runs.len() {
            0 => bail!("PR #{n} has no failed CI that can run again"),
            count => note += &format!("\nCI       {count} failed, only failed jobs run again"),
        },
        _ => {}
    }
    Ok(Planned {
        label: format!("#{n} {}", before.title),
        change,
        repo,
        note,
        text: shown,
        before,
    })
}

/// Unknown labels and people are refused now, because GitHub partly ignores them silently.
fn check_names(call: Call, repo: &str, item: &Value, edit: &mut Edit) -> Result<()> {
    if !edit.label.is_empty() {
        let path = format!("repos/{repo}/labels?per_page=100");
        let known = names(&call("GET", &path, None)?, "name");
        for label in &mut edit.label {
            let found = known.iter().find(|k| same(k, label)).with_context(|| {
                format!(
                    "there is no label \"{label}\". Available: {}",
                    known.join(" | ")
                )
            })?;
            label.clone_from(found);
        }
    }
    let there = |wanted: &[String], list: &Value, key: &str| {
        let has = names(list, key);
        match wanted.iter().find(|w| !has.iter().any(|h| same(h, w))) {
            Some(name) => bail!("#{} does not have {name}", item["number"]),
            None => Ok(()),
        }
    };
    there(&edit.unlabel, &item["labels"], "name")?;
    there(&edit.unassign, &item["assignees"], "login")?;
    for name in edit.assign.iter().chain(&edit.reviewer) {
        let path = format!("repos/{repo}/assignees/{name}");
        call("GET", &path, None).with_context(|| format!("{name} has no access to {repo}"))?;
    }
    Ok(())
}

fn people(edit: &Edit) -> String {
    let mut text = String::new();
    let row = |name: &str, add: &[String], remove: &[String]| {
        let add = add.iter().map(|v| format!("add {v}"));
        let all: Vec<_> = add
            .chain(remove.iter().map(|v| format!("remove {v}")))
            .collect();
        match all.is_empty() {
            true => String::new(),
            false => format!("\n{name:<8} {}", all.join(", ")),
        }
    };
    text += &row("Labels", &edit.label, &edit.unlabel);
    text += &row("Assigned", &edit.assign, &edit.unassign);
    text + &row("Reviewer", &edit.reviewer, &[])
}

fn changed(before: &Before, edit: &Edit) -> Result<String> {
    let mut lines = String::new();
    if let Some(title) = edit.title.as_ref().filter(|t| **t != before.title) {
        lines += &format!("- Title: {}\n+ Title: {title}\n\n", before.title);
    }
    let old = before.body.replace("\r\n", "\n");
    if let Some(body) = edit.body.as_ref().filter(|b| b.trim() != old.trim()) {
        lines += &diff(old.trim(), body);
    }
    let names = [
        &edit.label,
        &edit.unlabel,
        &edit.assign,
        &edit.unassign,
        &edit.reviewer,
    ];
    match lines.is_empty() {
        true if names.iter().all(|l| l.is_empty()) => bail!("this is already what it says"),
        true => Ok(lines),
        false => Ok(format!("{LINES}\n{lines}")),
    }
}

/// Whether this tag exists.
pub fn has_tag(call: Call, repo: &str, tag: &str) -> Result<bool> {
    // Also finds longer tags that start the same, but never fails if there is none.
    let path = format!(
        "repos/{repo}/git/matching-refs/tags/{}",
        tag.replace('+', "%2B")
    );
    let found = names(&call("GET", &path, None)?, "ref");
    Ok(found.contains(&format!("refs/tags/{tag}")))
}

fn plan_release(call: Call, repo: String, change: &Change, wanted: &Release) -> Result<Planned> {
    if has_tag(call, &repo, &wanted.tag)? {
        bail!("the tag {} already exists", wanted.tag);
    }
    let target = wanted.target.replace('+', "%2B");
    let commit = call("GET", &format!("repos/{repo}/commits/{target}"), None)
        .with_context(|| format!("{} is not on GitHub", wanted.target))?;
    let sha = text(&commit["sha"]);
    let message = text(&commit["commit"]["message"]);
    let subject = message.lines().next().unwrap_or_default();
    let kind = match (wanted.draft, wanted.prerelease) {
        (true, _) => "draft, only visible to people who can write",
        (_, true) => "pre-release",
        _ => "published as the latest version",
    };
    let short: String = sha.chars().take(8).collect();
    let mut note = format!(
        "Repo     {repo}\nTag      {}\nFrom     {}: {short} {subject}\nRelease  {kind}",
        wanted.tag, wanted.target
    );
    if !wanted.draft {
        note += "\n!! A new tag can start a deploy.";
    }
    let release = Release {
        target: sha,
        ..wanted.clone()
    };
    Ok(Planned {
        label: wanted.tag.clone(),
        text: format!("{}\n\n{}", wanted.title, wanted.body),
        change: Change {
            act: Act::Release(release),
            ..change.clone()
        },
        repo,
        note,
        before: Before::default(),
    })
}
