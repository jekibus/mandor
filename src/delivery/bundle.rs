//! Several commits, the push, and the PR in one proposal, approved once.

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::remote::{check_push, create_pr, push};
use super::{Commit, changed_files, head, prepare, show};
use crate::language::{en, many, say, t};
use crate::store::Worker;
use crate::worker::git;

/// What the leader writes, as JSON.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    #[serde(default)]
    pub commits: Vec<Part>,
    #[serde(default)]
    pub push: bool,
    /// A PR always includes the push.
    #[serde(default)]
    pub pr: Option<Pr>,
    /// Without the project check, with the user's permission.
    #[serde(default)]
    pub no_check: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub message: String,
    /// Empty means all changes that are left.
    #[serde(default)]
    pub files: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pr {
    pub title: String,
    #[serde(default)]
    pub body: String,
}

pub struct Bundle {
    /// Locked, each one on top of the one before.
    pub commits: Vec<Commit>,
    /// The last commit to send. Empty means no push.
    pub push: Option<String>,
    pub pr: Option<Pr>,
}

/// Start of the line above each commit.
const COMMIT: &str = "━━ Commit ";

pub fn parse(text: &str) -> Result<Plan> {
    let plan: Plan = serde_json::from_str(text).context("the plan is not valid JSON")?;
    if plan.commits.is_empty() && !plan.push && plan.pr.is_none() {
        bail!("the plan is empty: give commits, push, or pr");
    }
    if plan
        .pr
        .as_ref()
        .is_some_and(|pr| pr.title.trim().is_empty())
    {
        bail!("the PR title is empty");
    }
    Ok(plan)
}

fn amount(count: usize, name: &str) -> String {
    let more = if count == 1 { "" } else { "s" };
    format!("{count} {name}{more}")
}

/// Lock everything and write what the user reads: a summary, then the changes per commit.
pub fn prepare_bundle(w: &Worker, plan: Plan) -> Result<(Bundle, String)> {
    let dir = &w.worktree;
    if plan.pr.is_some() && w.pr.is_some() {
        bail!("this worker already has a PR, use push without pr");
    }
    let mut commits: Vec<Commit> = Vec::new();
    let mut list = String::new();
    let mut details = String::new();
    let total = plan.commits.len();
    for (n, part) in plan.commits.iter().enumerate() {
        let after = commits.last().map(|c| c.id.clone());
        let commit = prepare(dir, &part.message, &part.files, after.as_deref());
        let commit = commit.with_context(|| format!("commit {} of {total}", n + 1))?;
        let args = [
            "diff",
            "--name-only",
            "--no-renames",
            &commit.parent,
            &commit.id,
        ];
        let files = git(dir, &args)?.lines().count();
        let message = part.message.trim();
        let title = message.lines().next().unwrap_or_default();
        list += &format!("{}. {title}  ({})\n", n + 1, many(files, "file"));
        let changes = show(dir, &commit)?;
        details += &format!("\n{COMMIT}{} of {total} ━━\n{message}\n\n{changes}", n + 1);
        commits.push(commit);
    }
    let left = match commits.last() {
        Some(last) => !last.whole(),
        None => !changed_files(dir)?.is_empty(),
    };
    if left {
        list += t("\n!! Some changes are not part of this and stay uncommitted.\n");
    }
    let mut target = None;
    if plan.push || plan.pr.is_some() {
        let old = head(dir)?;
        let id = commits.last().map_or(old.clone(), |c| c.id.clone());
        let (line, known) = check_push(w, &id)?;
        list += &format!("\n{line}\n");
        let mut args = vec!["log", "--no-color", "--format=%h %s", &old];
        args.extend(known.iter().map(String::as_str));
        let earlier = git(dir, &args)?;
        if !earlier.trim().is_empty() {
            list += &say!("Commits made earlier are sent too:\n{}", earlier);
        }
        target = Some(id);
    }
    if let Some(pr) = &plan.pr {
        let base = w.base.as_deref().unwrap_or("?");
        list += &say!("\nNew PR into {}: {}\n{}\n", base, pr.title, pr.body.trim());
    }
    let mut steps = Vec::new();
    if total > 0 {
        steps.push(many(total, "commit"));
    }
    steps.extend(target.is_some().then(|| "push".into()));
    steps.extend(plan.pr.is_some().then(|| "PR".into()));
    let text = format!("{}\n\n{list}{details}", steps.join(", "));
    let bundle = Bundle {
        commits,
        push: target,
        pr: plan.pr,
    };
    Ok((bundle, text))
}

impl Bundle {
    pub fn title(&self) -> &'static str {
        match (self.commits.is_empty(), &self.push, &self.pr) {
            (false, None, _) => en("commits"),
            (false, Some(_), None) => en("commits + push"),
            (false, Some(_), Some(_)) => en("commits + push + PR"),
            (true, _, None) => en("push"),
            (true, _, Some(_)) => en("push + PR"),
        }
    }

    /// Put all commits on the branch in one step: either all of them, or none.
    pub fn commit(&self, w: &Worker) -> Result<()> {
        let Some((first, last)) = self.commits.first().zip(self.commits.last()) else {
            return Ok(());
        };
        let all = Commit {
            parent: first.parent.clone(),
            ..last.clone()
        };
        super::commit(w, &all)
    }

    /// Push and create the PR. An error says what was already done.
    pub fn send(&self, w: &Worker) -> Result<String> {
        let mut done = match self.commits.len() {
            0 => String::new(),
            n => format!("On the branch: {}. ", amount(n, "commit")),
        };
        let Some(id) = &self.push else {
            return Ok(done);
        };
        push(w, id).with_context(|| format!("{done}The push failed"))?;
        done += "Pushed. ";
        if let Some(pr) = &self.pr {
            let link = create_pr(w, &pr.title, &pr.body);
            let link = link.with_context(|| format!("{done}Creating the PR failed"))?;
            done += &format!("PR: {link}");
        }
        Ok(done)
    }
}
