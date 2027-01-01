//! A new PR between two branches, made by the user or proposed by a leader.
//! Only `open` changes GitHub.

use std::path::Path;

use anyhow::{Context, Result, bail};

use super::gh;
use crate::bases::Bases;
use crate::worker::fetch::fetch;
use crate::worker::{git, git_command};

/// The most commits listed in the text of the PR.
const LISTED: usize = 30;
/// Branches with many people's work, where the name of one commit says little.
const SHARED: [&str; 5] = ["dev", "develop", "staging", "main", "master"];

/// What the user can pick from.
#[derive(Debug, Default)]
pub struct Branches {
    /// On this computer, on GitHub, or both.
    pub all: Vec<String>,
    /// Only those on GitHub.
    pub remote: Vec<String>,
    pub from: String,
    pub to: String,
}

/// What the PR would contain.
#[derive(Clone, Debug, PartialEq)]
pub struct Compare {
    /// The last commit of the PR.
    pub head: String,
    /// The branch has to be pushed first, with this many new commits.
    pub push: Option<usize>,
    pub commits: usize,
    pub files: usize,
    /// Files with conflicts. `None`: not known.
    pub conflicts: Option<Vec<String>>,
    pub title: String,
    pub body: String,
    /// One line per commit.
    pub list: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct NewPr {
    pub from: String,
    pub to: String,
    pub title: String,
    pub body: String,
    pub draft: bool,
}

/// Get the latest branches. `last`: the target the user picked before.
pub fn branches(project: &Path, last: Option<&str>) -> Result<Branches> {
    let bases = Bases::load(project, None, last)?;
    if bases.local {
        bail!("This project has no remote, so a PR is not possible.");
    }
    fetch(project)?;
    let args = ["for-each-ref", "--format=%(refname:lstrip=2)", "refs/heads"];
    let mut all: Vec<String> = git(project, &args)?.lines().map(String::from).collect();
    all.extend(bases.names.iter().cloned());
    all.sort();
    all.dedup();
    let here = git(project, &["symbolic-ref", "-q", "--short", "HEAD"]);
    let here = here.map(|name| name.trim().to_string()).unwrap_or_default();
    Ok(Branches {
        from: if all.contains(&here) {
            here
        } else {
            bases.selected.clone()
        },
        all,
        remote: bases.names,
        to: bases.selected,
    })
}

fn count(project: &Path, args: &[&str]) -> Result<usize> {
    let args = [&["rev-list", "--count"], args].concat();
    Ok(git(project, &args)?.trim().parse()?)
}

/// The commit to use, and how many commits have to be pushed for it. `sent`: the branch is on
/// GitHub. An old copy of a branch that was deleted there does not count.
fn head(project: &Path, from: &str, sent: bool) -> Result<(String, Option<usize>)> {
    let id = |name: &str| -> Result<String> {
        let commit = format!("{name}^{{commit}}");
        let id = git(project, &["rev-parse", "-q", "--verify", &commit])?;
        Ok(id.trim().into())
    };
    let remote = format!("refs/remotes/origin/{from}");
    let own = id(&format!("refs/heads/{from}"));
    if !sent {
        let own = own.with_context(|| format!("branch {from} does not exist"))?;
        let new = count(project, &[&own, "--not", "--remotes=origin"])?;
        return Ok((own, Some(new)));
    }
    let theirs = id(&remote)?;
    let Ok(own) = own else {
        return Ok((theirs, None));
    };
    let ahead = count(project, &[&format!("{theirs}..{own}")])?;
    let behind = count(project, &[&format!("{own}..{theirs}")])?;
    match (ahead, behind) {
        (0, _) => Ok((theirs, None)),
        (_, 0) => Ok((own, Some(ahead))),
        _ => bail!(
            "{from} has {ahead} commits that are only here and {behind} that are only on GitHub. \
PULL it first in the GIT tab."
        ),
    }
}

/// Only reads, from what `branches` fetched.
pub fn compare(project: &Path, from: &str, to: &str, sent: bool) -> Result<Compare> {
    if from == to {
        bail!("Pick two different branches.");
    }
    let (head, push) = head(project, from, sent)?;
    between(project, from, to, head, push)
}

/// Only what is on GitHub now, without commits that are only on this computer.
pub fn compare_remote(project: &Path, from: &str, to: &str) -> Result<Compare> {
    if from == to {
        bail!("--from and --to are the same branch");
    }
    let bases = Bases::load(project, None, None)?;
    if bases.local {
        bail!("this project has no remote, so a PR is not possible");
    }
    for name in [from, to] {
        if !bases.names.iter().any(|n| n == name) {
            bail!("branch {name} is not on GitHub");
        }
    }
    fetch(project)?;
    let name = format!("refs/remotes/origin/{from}");
    let head = git(project, &["rev-parse", "-q", "--verify", &name])?;
    between(project, from, to, head.trim().into(), None)
}

fn between(
    project: &Path,
    from: &str,
    to: &str,
    head: String,
    push: Option<usize>,
) -> Result<Compare> {
    let base = format!("refs/remotes/origin/{to}");
    let range = format!("{base}..{head}");
    let commits = count(project, &[&range])?;
    if commits == 0 {
        bail!("{from} has no commits that are not in {to} yet.");
    }
    let both = format!("{base}...{head}");
    let files = git(project, &["diff", "--name-only", "-z", &both])
        .with_context(|| format!("{from} and {to} have no history in common"))?;
    let (title, body, list) = text(project, &range, from, to)?;
    Ok(Compare {
        push,
        commits,
        files: files.split('\0').filter(|f| !f.is_empty()).count(),
        conflicts: conflicts(project, &base, &head),
        title,
        body,
        list,
        head,
    })
}

/// A trial merge that touches no files or branches. Older versions of git cannot do this.
fn conflicts(project: &Path, base: &str, head: &str) -> Option<Vec<String>> {
    let args = ["merge-tree", "--write-tree", "--name-only", "--no-messages"];
    let out = git_command(project).args(args).args([base, head]).output();
    let out = out.ok()?;
    match out.status.code()? {
        0 => Some(Vec::new()),
        // The first line is the merged result.
        1 => {
            let text = String::from_utf8_lossy(&out.stdout);
            Some(text.lines().skip(1).map(String::from).collect())
        }
        _ => None,
    }
}

/// A first title and text from the commits.
fn text(project: &Path, range: &str, from: &str, to: &str) -> Result<(String, String, String)> {
    let log = |format: &str| {
        let text = git(
            project,
            &["log", "--no-merges", "--reverse", format, range, "--"],
        )?;
        let keep = |c: &char| !c.is_control() || *c == '\n';
        anyhow::Ok(text.chars().filter(keep).collect::<String>())
    };
    let subjects = log("--format=%s")?;
    let subjects: Vec<_> = subjects.lines().collect();
    let mut list: Vec<_> = subjects.iter().map(|s| format!("- {s}")).collect();
    if list.len() > LISTED {
        list.truncate(LISTED);
        list.push(format!("- and {} more commits", subjects.len() - LISTED));
    }
    let list = list.join("\n");
    if let [only] = subjects[..] {
        return Ok((only.into(), log("--format=%b")?.trim().into(), list));
    }
    let title = match subjects.first() {
        Some(first) if !SHARED.contains(&from) => first.to_string(),
        _ => format!("Merge {from} into {to}"),
    };
    Ok((title, list.clone(), list))
}

/// Number of the open PR between these branches, if there is one.
pub fn existing(project: &Path, from: &str, to: &str) -> Result<Option<u64>> {
    let (head, base) = (format!("--head={from}"), format!("--base={to}"));
    // A fork can have a branch with the same name.
    let filter = "[.[] | select(.isCrossRepository | not)][0].number // empty";
    let args = ["pr", "list", "--state=open", &head, &base];
    let args = [&args[..], &["--json", "number,isCrossRepository"]].concat();
    let text = gh(project, &[&args[..], &["--jq", filter]].concat(), "")?;
    match text.as_str() {
        "" => Ok(None),
        number => Ok(Some(number.parse().context("cannot read the PR number")?)),
    }
}

/// Create it and return its address. Only called after the user pressed the button.
pub fn open(project: &Path, pr: &NewPr) -> Result<String> {
    // Joined with "=", so that no value is read as another option.
    let (head, base) = (format!("--head={}", pr.from), format!("--base={}", pr.to));
    let title = format!("--title={}", pr.title);
    let mut args = vec!["pr", "create", &head, &base, &title, "--body-file=-"];
    if pr.draft {
        args.push("--draft");
    }
    gh(project, &args, &pr.body)
}

#[cfg(test)]
mod tests;
