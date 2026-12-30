//! `mandor fetch`: get the latest remote branches, without touching files or local branches.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result, bail};

use super::git;

/// Changed branches named in the answer.
const SHOWN: usize = 30;
const REFS: &str = "refs/remotes/origin/";

/// Remote branches and their last commit.
fn branches(dir: &Path) -> Result<BTreeMap<String, String>> {
    let list = git(
        dir,
        &["for-each-ref", "--format=%(refname) %(objectname)", REFS],
    )?;
    let pair = |line: &str| {
        let (name, id) = line.strip_prefix(REFS)?.split_once(' ')?;
        (name != "HEAD").then(|| (name.to_string(), id.to_string()))
    };
    Ok(list.lines().filter_map(pair).collect())
}

pub fn fetch(project: &Path) -> Result<String> {
    if git(project, &["remote", "get-url", "origin"]).is_err() {
        bail!("this project has no remote, so there is nothing to fetch");
    }
    let before = branches(project)?;
    // Project settings are ignored with `--refmap=`, so that they cannot update local branches.
    let spec = format!("+refs/heads/*:{REFS}*");
    let args = ["fetch", "-q", "--no-tags", "--refmap=", "origin", &spec];
    git(project, &args).context("the fetch failed")?;
    let after = branches(project)?;
    let changed: Vec<String> = after
        .iter()
        .filter(|(name, id)| before.get(*name) != Some(id))
        .map(|(name, _)| format!("origin/{name}"))
        .collect();
    let what = match changed.len() {
        0 => "Nothing new.".to_string(),
        n if n > SHOWN => {
            let rest = n - SHOWN;
            format!("Changed: {}, and {rest} more.", changed[..SHOWN].join(", "))
        }
        _ => format!("Changed: {}.", changed.join(", ")),
    };
    Ok(format!(
        "{what} The origin/ branches are up to date. Files in the project folder did not change, \
so read the latest code with `git show origin/<branch>:<path>`."
    ))
}
