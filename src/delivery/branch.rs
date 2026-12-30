//! Gives a worker its next branch in the same folder, so that one worker can do several issues with
//! a separate PR for each. Nothing is thrown away: unsaved work stops the switch.

use anyhow::{Context, Result, bail};

use super::{changed_files, head, merging};
use crate::store::Worker;
use crate::worker::git;

/// Commits on this branch that are neither on the remote nor on the base branch.
pub fn unsent(w: &Worker, branch: &str) -> Result<usize> {
    let branch = format!("refs/heads/{branch}");
    let local = match &w.base {
        Some(base) if w.local => format!("refs/heads/{base}"),
        _ => "HEAD".into(),
    };
    let args = ["rev-list", "--count", &branch, "--not", "--remotes", &local];
    Ok(git(&w.project, &args)?.trim().parse()?)
}

/// Switch to a new branch from the latest base, or back to an earlier branch of this worker.
pub fn switch(w: &Worker, branch: &str) -> Result<String> {
    let dir = &w.worktree;
    if w.pr.is_some() {
        bail!("this worker continues a PR on its own branch, propose another worker instead");
    }
    if w.branch == branch {
        bail!("worker {} is already on {branch}", w.name);
    }
    if merging(dir).is_some() || !changed_files(dir)?.is_empty() {
        bail!(
            "{} still has uncommitted changes, propose a commit first",
            w.branch
        );
    }
    let remote = w.base.is_some() && !w.local;
    let left = unsent(w, &w.branch)?;
    if remote && left > 0 {
        bail!(
            "{} still has {left} unpushed commits, push it first",
            w.branch
        );
    }
    let old = head(dir)?;
    let text = if w.earlier.iter().any(|b| b == branch) {
        git(dir, &["switch", "-q", "--no-guess", branch])?;
        format!("back on its earlier branch {branch}")
    } else {
        git(dir, &["check-ref-format", "--branch", branch]).context("invalid branch name")?;
        let (start, name) = match &w.base {
            Some(base) if base == branch => bail!("{branch} is the base branch"),
            Some(base) if remote => (super::remote::fetch(dir, base)?, format!("origin/{base}")),
            Some(base) => (format!("refs/heads/{base}"), base.clone()),
            None => (
                git(&w.project, &["rev-parse", "HEAD"])?.trim().into(),
                "HEAD".into(),
            ),
        };
        // Without tracking, so that a push never goes to the base branch.
        git(dir, &["switch", "-q", "--no-track", "-c", branch, &start])?;
        format!("on the new branch {branch}, made from the latest {name}")
    };
    let range = [
        &old,
        "HEAD",
        "--",
        ":(glob)**/package.json",
        ":(glob)**/*lock*",
    ];
    let packages = git(dir, &[&["diff", "--name-only"][..], &range].concat())?;
    let note = match packages.trim() {
        "" => "",
        _ => " The package files differ from the previous branch, so it may have to install again.",
    };
    Ok(format!(
        "Worker {} is now {text}. The work on {} is not in its folder anymore.{note} Tell it so \
when you send the next task.",
        w.name, w.branch
    ))
}
