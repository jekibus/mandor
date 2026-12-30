//! Commit, push, and PR for a worker's result. Run by Mandor, not by the worker.

mod branch;
mod bundle;
mod remote;

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};

pub use self::branch::{switch, unsent};
pub use self::bundle::{Bundle, COMMIT, Plan, parse, prepare_bundle};
pub use self::remote::{create_pr, pr_status, prepare_push, prepare_sync, push, sync};
use crate::store::Worker;
use crate::worker::git;

/// Diff lines shown in the Inbox.
const DIFF_LINES: usize = 4000;

/// A commit whose content is locked, but that is not on the branch yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub id: String,
    pub parent: String,
    /// Content of this commit, and of the worker's whole folder when it was proposed.
    pub tree: String,
    pub folder: String,
    /// Finishes a merge in progress.
    pub merge: bool,
}

impl Commit {
    /// This commit contains all changes in the worker's folder.
    pub fn whole(&self) -> bool {
        self.tree == self.folder
    }
}

pub fn head(worktree: &Path) -> Result<String> {
    Ok(git(worktree, &["rev-parse", "HEAD"])?.trim().into())
}

fn merging(worktree: &Path) -> Option<String> {
    let id = git(worktree, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]);
    id.ok().map(|id| id.trim().into())
}

/// Copies of `.env*` hold secrets. Examples such as `.env.example` may be included.
/// Claude Code's temporary notes are left out too.
fn secret(path: &str) -> bool {
    if path.starts_with(".claude/.cc-writes") {
        return true;
    }
    let name = path.rsplit('/').next().unwrap_or(path);
    let example = ["example", "sample", "template"];
    name.starts_with(".env") && !example.iter().any(|e| name.ends_with(e))
}

/// Lock the file contents into a commit without touching the branch. Later worker changes
/// are not included, so what the user approves is what they saw.
/// `after` is the previous commit proposal that is still undecided.
pub fn prepare(w: &Path, message: &str, files: &[String], after: Option<&str>) -> Result<Commit> {
    if message.trim().is_empty() {
        bail!("the commit message is empty");
    }
    let merge = merging(w);
    if merge.is_some() && (!files.is_empty() || after.is_some()) {
        bail!("a merge must be committed on its own and in full, without --file");
    }
    let parent = match after {
        Some(id) => id.to_string(),
        None => head(w)?,
    };
    let tree = snapshot(w, &parent, files)?;
    let old = git(w, &["rev-parse", &format!("{parent}^{{tree}}")])?;
    if merge.is_none() && old.trim() == tree {
        bail!("there are no changes to commit");
    }
    let mut args = vec!["commit-tree", &tree, "-p", &parent];
    if let Some(id) = &merge {
        args.extend(["-p", id]);
    }
    args.extend(["-m", message.trim()]);
    let id = git(w, &args)?.trim().to_string();
    let folder = match files {
        [] => tree.clone(),
        _ => snapshot(w, &parent, &[])?,
    };
    Ok(Commit {
        id,
        parent,
        tree,
        folder,
        merge: merge.is_some(),
    })
}

/// Marker for the current content of the worker's whole folder.
pub fn folder(w: &Path) -> Result<String> {
    snapshot(w, &head(w)?, &[])
}

fn snapshot(w: &Path, parent: &str, files: &[String]) -> Result<String> {
    let index = std::env::temp_dir().join(format!("mandor-{}", uuid::Uuid::new_v4()));
    let tree = snapshot_with(w, &index, parent, files);
    let _ = fs::remove_file(&index);
    tree
}

fn snapshot_with(w: &Path, index: &Path, parent: &str, files: &[String]) -> Result<String> {
    // `:(literal)` so that file names are not read as patterns.
    let mut paths: Vec<String> = files.iter().map(|f| format!(":(literal){f}")).collect();
    if paths.is_empty() {
        paths.push(".".into());
    }
    let run = |args: &[&str]| crate::worker::git_with(w, args, &[("GIT_INDEX_FILE", index)]);
    run(&["read-tree", parent])?;
    let mut add = vec!["add", "-A", "--"];
    add.extend(paths.iter().map(String::as_str));
    run(&add)?;
    let added = [
        "diff",
        "--cached",
        "--name-only",
        "--no-renames",
        "--diff-filter=A",
        "-z",
    ];
    let added = run(&[&added[..], &[parent]].concat())?;
    for name in added.split('\0').filter(|n| secret(n)) {
        run(&["update-index", "--force-remove", "--", name])?;
    }
    Ok(run(&["write-tree"])?.trim().into())
}

/// A file summary and then the changes, for the user to read.
pub fn show(w: &Path, commit: &Commit) -> Result<String> {
    let range = [commit.parent.as_str(), commit.id.as_str()];
    let base = ["diff", "--no-ext-diff", "--no-textconv", "--no-color"];
    let stat = git(w, &[&base[..], &["--stat=70"], &range].concat())?;
    let diff = git(w, &[&base[..], &range].concat())?;
    let count = diff.lines().count();
    let mut text = format!("{stat}\n");
    for line in diff.lines().take(DIFF_LINES) {
        text += line;
        text.push('\n');
    }
    if count > DIFF_LINES {
        let rest = count - DIFF_LINES;
        text += &format!(
            "\n!! {rest} more lines are NOT shown. See them in {}",
            w.display()
        );
    }
    Ok(text)
}

/// Add an approved commit to the branch. Files in the worktree are not touched.
pub fn commit(w: &Worker, commit: &Commit) -> Result<()> {
    let name = format!("refs/heads/{}", w.branch);
    let moved = git(
        &w.worktree,
        &["update-ref", &name, &commit.id, &commit.parent],
    );
    moved.context("the branch has changed since this was proposed")?;
    if commit.merge {
        git(&w.worktree, &["merge", "--quit"])?;
    }
    git(&w.worktree, &["reset", "-q"]).map(drop)
}

/// Uncommitted files, without the `.env*` copies.
pub fn changed_files(w: &Path) -> Result<Vec<String>> {
    let list = git(w, &["status", "--porcelain", "-z", "--no-renames"])?;
    let names = list.split('\0').filter_map(|l| l.get(3..));
    Ok(names.filter(|n| !secret(n)).map(String::from).collect())
}
