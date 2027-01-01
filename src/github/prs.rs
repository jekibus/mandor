//! List of open PRs, and merging at the user's request.

use crate::language::{en, say, t};
use std::collections::HashMap;
use std::path::Path;
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::{Item, LIMIT, Tone, gh};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ci {
    Missing,
    Running,
    Failed,
    Passed,
}

/// One CI result. Its content differs between GitHub Actions and other services.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Run {
    name: Option<String>,
    context: Option<String>,
    workflow_name: Option<String>,
    started_at: Option<String>,
    status: Option<String>,
    conclusion: Option<String>,
    state: Option<String>,
}

impl Run {
    fn result(&self) -> Ci {
        let filled = |text: &Option<String>| text.clone().filter(|t| !t.is_empty());
        let result = filled(&self.conclusion).or_else(|| filled(&self.state));
        match result.as_deref() {
            Some("SUCCESS" | "NEUTRAL" | "SKIPPED") => Ci::Passed,
            None | Some("PENDING" | "EXPECTED") => Ci::Running,
            Some(_) => Ci::Failed,
        }
    }
}

#[derive(Debug, Deserialize)]
struct Login {
    login: String,
}

#[derive(Debug, Deserialize)]
struct Review {
    state: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pr {
    number: u64,
    title: String,
    is_draft: bool,
    is_cross_repository: bool,
    head_ref_name: String,
    mergeable: String,
    status_check_rollup: Vec<Run>,
    latest_reviews: Vec<Review>,
}

const FIELDS: &str =
    "number,title,isDraft,isCrossRepository,headRefName,mergeable,statusCheckRollup,latestReviews";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Full {
    #[serde(flatten)]
    pr: Pr,
    state: String,
    merge_state_status: String,
    base_ref_name: String,
    head_ref_oid: String,
    author: Login,
    commits: Vec<serde_json::Value>,
}

/// A PR that was checked and may be merged.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    pub number: u64,
    pub base: String,
    /// The last commit. The merge is cancelled if this changes.
    pub head: String,
    /// Summary for the confirmation.
    pub text: Vec<String>,
}

/// For a job that was run again, only the last result counts.
fn ci(runs: &[Run]) -> Ci {
    let mut last: HashMap<_, &Run> = HashMap::new();
    for run in runs {
        let old = last.entry((&run.name, &run.context, &run.workflow_name));
        let old = old.or_insert(run);
        if run.started_at >= old.started_at {
            *old = run;
        }
    }
    let results: Vec<Ci> = last.values().map(|r| r.result()).collect();
    let worst = [Ci::Failed, Ci::Running, Ci::Passed];
    let found = worst.into_iter().find(|c| results.contains(c));
    found.unwrap_or(Ci::Missing)
}

fn ci_text(ci: Ci) -> &'static str {
    match ci {
        Ci::Missing => en("no CI"),
        Ci::Running => en("CI running"),
        Ci::Failed => en("CI failed"),
        Ci::Passed => en("CI passed"),
    }
}

/// Also compared, so it is only translated when it is shown.
const CHANGES: &str = en("changes requested");

fn review_text(reviews: &[Review]) -> &'static str {
    let has = |state: &str| reviews.iter().any(|r| r.state == state);
    match (has("CHANGES_REQUESTED"), has("APPROVED")) {
        (true, _) => CHANGES,
        (_, true) => en("approved"),
        _ => en("no review yet"),
    }
}

pub fn list(project: &Path) -> Result<Vec<Item>> {
    let limit = LIMIT.to_string();
    let args = ["pr", "list", "--limit", &limit, "--json", FIELDS];
    parse(&gh(project, &args, "")?)
}

fn parse(text: &str) -> Result<Vec<Item>> {
    let prs: Vec<Pr> = serde_json::from_str(text).context("cannot read the answer from gh")?;
    let item = |pr: Pr| {
        let ci = ci(&pr.status_check_rollup);
        let review = review_text(&pr.latest_reviews);
        let conflict = pr.mergeable == "CONFLICTING";
        let mut parts = vec![ci_text(ci), review];
        if conflict {
            parts.insert(0, en("conflict"));
        }
        if pr.is_draft {
            parts.insert(0, en("draft"));
        }
        let tone = match ci {
            _ if conflict || review == CHANGES => Tone::Bad,
            Ci::Failed => Tone::Bad,
            Ci::Running => Tone::Wait,
            _ if pr.is_draft => Tone::Wait,
            _ => Tone::Good,
        };
        Item {
            number: pr.number,
            title: pr.title,
            status: Some((
                parts.into_iter().map(t).collect::<Vec<_>>().join(" · "),
                tone,
            )),
            branch: (!pr.is_cross_repository).then_some(pr.head_ref_name),
            who: Vec::new(),
        }
    };
    Ok(prs.into_iter().map(item).collect())
}

/// Read the latest state, and refuse if it is not ready to merge.
pub fn check(project: &Path, number: u64) -> Result<Check> {
    let fields = format!("{FIELDS},state,mergeStateStatus,baseRefName,headRefOid,author,commits");
    let number = number.to_string();
    for _ in 0..4 {
        let text = gh(project, &["pr", "view", &number, "--json", &fields], "")?;
        let full: Full = serde_json::from_str(&text).context("cannot read the answer from gh")?;
        // GitHub only computes conflicts after being asked.
        if full.state == "OPEN" && full.pr.mergeable == "UNKNOWN" {
            thread::sleep(Duration::from_secs(2));
            continue;
        }
        return judge(full);
    }
    bail!("GitHub is still checking for conflicts. Try again in a moment.")
}

fn judge(full: Full) -> Result<Check> {
    let pr = &full.pr;
    let ci = ci(&pr.status_check_rollup);
    if full.state != "OPEN" {
        bail!("This PR is no longer open.");
    }
    if pr.is_draft {
        bail!("This PR is still a draft.");
    }
    if pr.mergeable != "MERGEABLE" {
        bail!("This PR has conflicts with {}.", full.base_ref_name);
    }
    match ci {
        Ci::Failed => bail!("CI failed. Use [FIX] to plan a fix."),
        Ci::Running => bail!("CI is still running."),
        _ => {}
    }
    if full.merge_state_status == "BLOCKED" {
        bail!("The repository rules do not allow merging this PR yet.");
    }
    let count = full.commits.len();
    let text = vec![
        pr.title.clone(),
        say!(
            "{} · {} commits · by {}",
            pr.head_ref_name,
            count,
            full.author.login
        ),
        say!(
            "{} · no conflicts · {}",
            t(ci_text(ci)),
            t(review_text(&pr.latest_reviews))
        ),
        t("!! Merging may start a deploy.").into(),
    ];
    Ok(Check {
        number: pr.number,
        base: full.base_ref_name,
        head: full.head_ref_oid,
        text,
    })
}

/// Merge with a merge commit. Only called after the user approves. Never
/// bypasses repo rules, and does not delete the branch.
pub fn merge(project: &Path, seen: &Check) -> Result<()> {
    let now = check(project, seen.number)?;
    if (&now.head, &now.base) != (&seen.head, &seen.base) {
        bail!("This PR has changed since you opened this dialog. Check it again.");
    }
    let number = seen.number.to_string();
    let head = ["--match-head-commit", seen.head.as_str()];
    let args = [&["pr", "merge", number.as_str(), "--merge"][..], &head].concat();
    gh(project, &args, "").map(drop)
}

#[cfg(test)]
mod tests;
