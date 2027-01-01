//! What the user needs to know before approving a command.

use anyhow::Result;

use super::{Kind, Op, Runner};
use crate::language::{say, t};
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
        1 => t("1 commit").into(),
        n => say!("{} commits", n),
    }
}

/// `None` means it runs right away.
pub fn plan(git: &Runner, op: &Op) -> Result<Option<Plan>> {
    let here = git.branch().unwrap_or(t("(no branch)").into());
    let (title, lines, button) = match op {
        Op::Merge(from) => {
            let new = git.count(&[&format!("HEAD..{}", from.full())])?;
            let own = git.count(&[&format!("{}..HEAD", from.full())])?;
            let mut lines = vec![say!("{} from {}.", commits(new), from.name)];
            if own > 0 && new > 0 {
                lines.push(say!("{} has {} of its own.", here, commits(own)));
            }
            (say!("Merge into {}?", here), lines, t("[Y MERGE]"))
        }
        Op::Push(target) => {
            let remote = git.remote(target);
            let sent = format!("refs/remotes/{remote}/{}", target.name);
            let line = match target.kind {
                Kind::Tag => t("One tag.").into(),
                _ => match git.count(&[&target.full(), &format!("^{sent}")]) {
                    Ok(0) => t("Nothing new since the last fetch.").into(),
                    Ok(n) => format!("{}.", commits(n)),
                    Err(_) => say!("New branch on {}.", remote),
                },
            };
            let title = say!("Push {} to {}?", target.name, remote);
            (title, vec![line], t("[Y PUSH]"))
        }
        Op::Revert(id) => {
            let mut lines = vec![
                subject(git, id)?,
                say!("Adds a new commit to {} that undoes it.", here),
            ];
            if git.parents(id)? > 1 {
                lines.push(t("It is a merge: everything it brought in is undone.").into());
            }
            (say!("Revert {}?", id), lines, t("[Y REVERT]"))
        }
        Op::Soft(id) | Op::Hard(id) => {
            let hard = matches!(op, Op::Hard(_));
            let range = format!("{id}..HEAD");
            let gone = git.count(&[&range])?;
            let unsent = git.count(&[&range, "--not", "--remotes"])?;
            let mut lines = vec![subject(git, id)?];
            lines.push(match hard {
                true => say!("{} removed from {}.", commits(gone), here),
                false => say!("{} undone, the changes stay in files.", commits(gone)),
            });
            if git
                .git(&["merge-base", "--is-ancestor", id, "HEAD"])
                .is_err()
            {
                lines.push(say!("!! This commit is not part of {}.", here));
            }
            if gone > unsent {
                lines.push(say!("!! Already pushed: {}.", gone - unsent));
            }
            let dirty = if hard { git.dirty()? } else { 0 };
            if dirty > 0 {
                lines.push(say!("Uncommitted files go to git stash: {}.", dirty));
            }
            match hard {
                true => (
                    say!("HARD reset {} to {}?", here, id),
                    lines,
                    t("[Y RESET]"),
                ),
                false => (
                    say!("Soft reset {} to {}?", here, id),
                    lines,
                    t("[Y RESET]"),
                ),
            }
        }
        Op::Discard(paths) => {
            let mut lines: Vec<_> = paths.iter().take(NAMES).map(|p| clip(p, TITLE)).collect();
            if paths.len() > NAMES {
                lines.push(say!("and {} more", paths.len() - NAMES));
            }
            lines.push(t("Edits are LOST. New files go to ~/.mandor/trash.").into());
            let title = match paths.len() {
                1 => t("Discard changes in 1 file?").into(),
                n => say!("Discard changes in {} files?", n),
            };
            (title, lines, t("[Y DISCARD]"))
        }
        Op::Abort(what) => {
            let line = t("Conflict fixes made so far will be lost.").into();
            let title = say!("Abort the {}?", what.name());
            (title, vec![line], t("[Y ABORT]"))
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
