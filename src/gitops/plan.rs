//! What the user needs to know before approving a command.

use anyhow::Result;

use super::{Kind, Op, Runner};
use crate::text::clip;

const TITLE: usize = 44;
/// The most files listed by name.
const NAMES: usize = 5;

pub struct Plan {
    pub title: String,
    pub text: String,
    pub button: &'static str,
}

fn commits(count: usize) -> String {
    match count {
        1 => "1 commit".into(),
        n => format!("{n} commits"),
    }
}

/// `None` means it runs right away.
pub fn plan(git: &Runner, op: &Op) -> Result<Option<Plan>> {
    let here = git.branch().unwrap_or("(no branch)".into());
    let (title, lines, button) = match op {
        Op::Merge(from) => {
            let new = git.count(&[&format!("HEAD..{}", from.full())])?;
            let own = git.count(&[&format!("{}..HEAD", from.full())])?;
            let mut lines = vec![format!("{} from {}.", commits(new), from.name)];
            if own > 0 && new > 0 {
                lines.push(format!("{here} has {} of its own.", commits(own)));
            }
            (format!("Merge into {here}?"), lines, "[Y MERGE]")
        }
        Op::Push(target) => {
            let remote = git.remote(target);
            let sent = format!("refs/remotes/{remote}/{}", target.name);
            let line = match target.kind {
                Kind::Tag => "One tag.".into(),
                _ => match git.count(&[&target.full(), &format!("^{sent}")]) {
                    Ok(0) => "Nothing new since the last fetch.".into(),
                    Ok(n) => format!("{}.", commits(n)),
                    Err(_) => format!("New branch on {remote}."),
                },
            };
            let title = format!("Push {} to {remote}?", target.name);
            (title, vec![line], "[Y PUSH]")
        }
        Op::Revert(id) => {
            let mut lines = vec![
                subject(git, id)?,
                format!("Adds a new commit to {here} that undoes it."),
            ];
            if git.parents(id)? > 1 {
                lines.push("It is a merge: everything it brought in is undone.".into());
            }
            (format!("Revert {id}?"), lines, "[Y REVERT]")
        }
        Op::Soft(id) | Op::Hard(id) => {
            let hard = matches!(op, Op::Hard(_));
            let range = format!("{id}..HEAD");
            let gone = git.count(&[&range])?;
            let unsent = git.count(&[&range, "--not", "--remotes"])?;
            let mut lines = vec![subject(git, id)?];
            lines.push(match hard {
                true => format!("{} removed from {here}.", commits(gone)),
                false => format!("{} undone, the changes stay in files.", commits(gone)),
            });
            if git
                .git(&["merge-base", "--is-ancestor", id, "HEAD"])
                .is_err()
            {
                lines.push(format!("!! This commit is not part of {here}."));
            }
            if gone > unsent {
                lines.push(format!("!! Already pushed: {}.", gone - unsent));
            }
            let dirty = if hard { git.dirty()? } else { 0 };
            if dirty > 0 {
                lines.push(format!("Uncommitted files go to git stash: {dirty}."));
            }
            match hard {
                true => (format!("HARD reset {here} to {id}?"), lines, "[Y RESET]"),
                false => (format!("Soft reset {here} to {id}?"), lines, "[Y RESET]"),
            }
        }
        Op::Discard(paths) => {
            let mut lines: Vec<_> = paths.iter().take(NAMES).map(|p| clip(p, TITLE)).collect();
            if paths.len() > NAMES {
                lines.push(format!("and {} more", paths.len() - NAMES));
            }
            lines.push("Edits are LOST. New files go to ~/.mandor/trash.".into());
            let title = match paths.len() {
                1 => "Discard changes in 1 file?".into(),
                n => format!("Discard changes in {n} files?"),
            };
            (title, lines, "[Y DISCARD]")
        }
        Op::Abort(what) => {
            let line = "Conflict fixes made so far will be lost.".into();
            let title = format!("Abort the {}?", what.name());
            (title, vec![line], "[Y ABORT]")
        }
        Op::Fetch | Op::Pull | Op::Switch(_) => return Ok(None),
        Op::Branch(..) | Op::Tag(..) | Op::Commit(..) => return Ok(None),
    };
    Ok(Some(Plan {
        title: format!(" {title} "),
        text: lines.join("\n"),
        button,
    }))
}

fn subject(git: &Runner, id: &str) -> Result<String> {
    let text = git.git(&["log", "-1", "--format=%s", id, "--"])?;
    let text: String = text.chars().filter(|c| !c.is_control()).collect();
    Ok(clip(&text, TITLE))
}
