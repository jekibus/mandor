//! Push, merging the base branch, and PRs.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::{changed_files, head, merging};
use crate::github::gh;
use crate::language::{say, t};
use crate::store::Worker;
use crate::worker::git;

pub(super) fn fetch(w: &Path, base: &str) -> Result<String> {
    let name = format!("refs/remotes/origin/{base}");
    git(
        w,
        &[
            "fetch",
            "-q",
            "origin",
            &format!("+refs/heads/{base}:{name}"),
        ],
    )?;
    Ok(name)
}

fn count(w: &Path, range: &str) -> Result<usize> {
    Ok(git(w, &["rev-list", "--count", range])?.trim().parse()?)
}

fn clean(w: &Path) -> Result<bool> {
    Ok(changed_files(w)?.is_empty())
}

fn base(w: &Worker) -> Result<&str> {
    if w.local {
        bail!("this project has no remote, so push and PR are not possible");
    }
    w.base.as_deref().context("this worker has no base branch")
}

/// Branches the worker's branch must already contain: the branch of a continued PR, because
/// others can add commits there, then the base branch.
fn sources(w: &Worker) -> Result<Vec<&str>> {
    let base = base(w)?;
    let own = w.pr.as_ref().map(|pr| pr.branch.as_str());
    Ok(own.into_iter().chain([base]).collect())
}

/// Whether this commit can be pushed: where it goes, and what is already there as `^<ref>`.
pub(super) fn check_push(w: &Worker, id: &str) -> Result<(String, Vec<String>)> {
    let mut known = Vec::new();
    for name in sources(w)? {
        let remote = fetch(&w.worktree, name)?;
        let behind = count(&w.worktree, &format!("{id}..{remote}"))?;
        if behind > 0 {
            bail!("{behind} commits behind origin/{name}, run `worker sync` first");
        }
        known.push(format!("^{remote}"));
    }
    let target = w.remote_branch();
    let sent = format!("refs/remotes/origin/{target}");
    let sent = git(&w.worktree, &["rev-parse", "-q", "--verify", &sent]);
    if sent.is_ok_and(|sent| sent.trim() == id) {
        bail!("all commits are already pushed");
    }
    let fresh = count_new(&w.worktree, id, &known)?;
    if fresh == 0 {
        bail!("there are no commits to push yet");
    }
    let pr = w.pr.as_ref().map(|pr| format!(" (PR #{})", pr.number));
    let text = say!(
        "Push to origin/{}{}, up to date with origin/{}.",
        target,
        pr.unwrap_or_default(),
        base(w)?
    );
    Ok((text, known))
}

fn count_new(w: &Path, id: &str, known: &[String]) -> Result<usize> {
    let mut args = vec!["rev-list", "--count", id];
    args.extend(known.iter().map(String::as_str));
    Ok(git(w, &args)?.trim().parse()?)
}

/// Check before a push: the commits to send and their summary.
pub fn prepare_push(w: &Worker) -> Result<(String, String)> {
    let id = head(&w.worktree)?;
    let (line, known) = check_push(w, &id)?;
    let mut log = vec!["log", "--no-color", "--stat=70", "--format=%n%h %s", &id];
    log.extend(known.iter().map(String::as_str));
    let log = git(&w.worktree, &log)?;
    let left = match clean(&w.worktree)? {
        true => "",
        false => t("\n!! Some changes are uncommitted and will not be pushed.\n"),
    };
    let text = format!("{line}\n{left}{log}");
    Ok((id, text))
}

/// Never forces, and only to that worker's own branch.
pub fn push(w: &Worker, id: &str) -> Result<()> {
    if w.base.as_deref() == Some(w.remote_branch()) {
        bail!("the worker's branch is the same as the target branch");
    }
    let target = format!("{id}:refs/heads/{}", w.remote_branch());
    git(&w.worktree, &["push", "-q", "origin", &target]).map(drop)
}

/// Check before merging, so that the user is not asked about nothing.
pub fn prepare_sync(w: &Worker) -> Result<String> {
    let sources = sources(w)?;
    if !clean(&w.worktree)? {
        bail!("there are still uncommitted changes");
    }
    let mut text = String::new();
    for name in &sources {
        let range = format!("HEAD..{}", fetch(&w.worktree, name)?);
        let behind = count(&w.worktree, &range)?;
        if behind > 0 {
            let args = ["log", "--no-color", "--format=%h %an: %s", &range];
            let log = git(&w.worktree, &args)?;
            let into = w.branch_label();
            text += &say!(
                "Merge {} commits from origin/{} into {}.\n\n{}\n",
                behind,
                name,
                into,
                log
            );
        }
    }
    if text.is_empty() {
        let names = sources.join(" and origin/");
        bail!("already up to date with origin/{names}, nothing to merge");
    }
    Ok(text)
}

/// Merge the branches in `sources` into the worker's branch. Conflicts are left for the
/// worker to resolve, and the rest is merged by the next sync.
pub fn sync(w: &Worker) -> Result<String> {
    let sources = sources(w)?;
    if !clean(&w.worktree)? {
        bail!("there are still uncommitted changes");
    }
    let mut done = Vec::new();
    for name in sources {
        let (text, conflict) = merge(w, name)?;
        done.push(text);
        if conflict {
            break;
        }
    }
    Ok(done.join("\n"))
}

/// Returns the result, and whether there is a conflict.
fn merge(w: &Worker, name: &str) -> Result<(String, bool)> {
    let remote = fetch(&w.worktree, name)?;
    let behind = count(&w.worktree, &format!("HEAD..{remote}"))?;
    if behind == 0 {
        return Ok((format!("Already up to date with origin/{name}."), false));
    }
    let message = format!("Merge origin/{name} into {}", w.remote_branch());
    let args = ["merge", "-q", "--no-edit", "-m", &message, &remote];
    let from = format!("Merged {behind} commits from origin/{name}");
    match git(&w.worktree, &args) {
        Ok(_) => Ok((format!("{from} without conflicts."), false)),
        Err(e) if merging(&w.worktree).is_some() => {
            let files = git(&w.worktree, &["diff", "--name-only", "--diff-filter=U"])?;
            let text = format!(
                "{from}, but there are CONFLICTS in:\n{files}\
Ask the worker to resolve them, then propose `worker commit` without --file. ({e:#})"
            );
            Ok((text, true))
        }
        Err(e) => Err(e),
    }
}

/// The main folder, so that `gh` does not read settings from the worktree.
fn main_folder(w: &Worker) -> &PathBuf {
    &w.project
}

pub fn create_pr(w: &Worker, title: &str, body: &str) -> Result<String> {
    let args = ["pr", "create", "--base", base(w)?, "--head", &w.branch];
    let args = [&args[..], &["--title", title, "--body-file", "-"]].concat();
    gh(main_folder(w), &args, body)
}

/// PR and CI status. Read-only, so no approval is needed.
pub fn pr_status(w: &Worker) -> Result<String> {
    let fields = "url,state,mergeable,mergeStateStatus,reviewDecision,statusCheckRollup";
    let filter = r#""\(.url) \(.state)\nmerge: \(.mergeable) \(.mergeStateStatus)\nreview: \(.reviewDecision)\n" + ([.statusCheckRollup[] | "\(.name // .context): \(.conclusion // .state // .status) \(.status // "")"] | join("\n"))"#;
    let args = [
        "pr",
        "view",
        w.remote_branch(),
        "--json",
        fields,
        "--jq",
        filter,
    ];
    gh(main_folder(w), &args, "")
}
