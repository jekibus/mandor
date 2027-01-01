//! State of an old worker's worktree, and how to delete it without losing work.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Result, bail};

use crate::delivery::{changed_files, unsent};
use crate::language::{say, t};
use crate::store::Worker;
use crate::worker::{git, repo};

/// A program that was just stopped may still write for a moment.
const TRIES: usize = 5;
const PAUSE: Duration = Duration::from_millis(300);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Uncommitted files. Lost if the worktree is deleted.
    pub changed: usize,
    /// Commits that only exist on this laptop.
    pub unsent: usize,
    /// The branches that have them. They are kept.
    pub kept: Vec<String>,
    /// Without `node_modules`, whose content shares disk space with the main folder.
    pub kilobytes: u64,
}

impl State {
    pub fn read(w: &Worker) -> Result<Self> {
        let left = branches(w)?.into_iter().filter(|(_, n)| *n > 0);
        let (kept, counts): (Vec<_>, Vec<_>) = left.map(|(b, n)| (b.clone(), n)).unzip();
        let unsent = counts.iter().sum();
        // A folder the user already deleted.
        if !w.worktree.exists() {
            return Ok(Self {
                unsent,
                kept,
                ..Self::default()
            });
        }
        let size = du(&w.worktree).output()?;
        let size = String::from_utf8_lossy(&size.stdout);
        let kilobytes = size.split_whitespace().next().and_then(|n| n.parse().ok());
        Ok(Self {
            changed: changed_files(&w.worktree)?.len(),
            unsent,
            kept,
            kilobytes: kilobytes.unwrap_or(0),
        })
    }

    pub fn text(&self) -> String {
        let mut parts = Vec::new();
        if self.changed > 0 {
            parts.push(say!("{} uncommitted", self.changed));
        }
        if self.unsent > 0 {
            parts.push(say!("{} unpushed", self.unsent));
        }
        if parts.is_empty() {
            parts.push(t("clean").into());
        }
        parts.push(match self.kilobytes / 1024 {
            0 => "< 1 MB".into(),
            mb if mb < 1024 => format!("{mb} MB"),
            mb => format!("{:.1} GB", mb as f64 / 1024.0),
        });
        parts.join(" · ")
    }
}

fn du(dir: &Path) -> Command {
    let mut command = Command::new("du");
    match cfg!(target_os = "macos") {
        true => command.args(["-sk", "-I", "node_modules"]),
        false => command.args(["-sk", "--exclude=node_modules"]),
    };
    command.arg(dir);
    command
}

/// Every branch the worker had, with the number of its commits that only exist here.
fn branches(w: &Worker) -> Result<Vec<(&String, usize)>> {
    let all = w.earlier.iter().chain([&w.branch]);
    all.map(|b| Ok((b, unsent(w, b)?))).collect()
}

/// Delete the folder completely, including `node_modules` and files ignored by git.
fn remove_folder(root: &Path, dir: &Path) -> Result<()> {
    let removed = git(
        root,
        &["worktree", "remove", "--force", &dir.to_string_lossy()],
    );
    match removed {
        // Git agreed to the deletion, there are just files left in the way.
        Err(e) if !format!("{e:#}").contains("failed to delete") => return Err(e),
        _ => {}
    }
    for _ in 0..TRIES {
        if fs::symlink_metadata(dir).is_err() {
            break;
        }
        // A folder that cannot be written to holds on to its content.
        let _ = Command::new("chmod").args(["-R", "u+w"]).arg(dir).output();
        if fs::remove_dir_all(dir).is_err() {
            sleep(PAUSE);
        }
    }
    if fs::symlink_metadata(dir).is_ok() {
        bail!(
            "some files could not be deleted, try again: {}",
            dir.display()
        );
    }
    git(root, &["worktree", "prune"])?;
    // Only succeeds if the project has no other workers.
    if let Some(parent) = dir.parent() {
        let _ = fs::remove_dir(parent);
    }
    Ok(())
}

/// Delete the worktree. Its branches go too, but only those whose commits all exist elsewhere.
/// `seen` is the state the user saw when approving.
pub fn remove(w: &Worker, seen: &State) -> Result<String> {
    let now = State::read(w)?;
    if now.changed > seen.changed || now.unsent > seen.unsent {
        bail!("this worker has new changes, check again before deleting");
    }
    let root = repo(&w.project)?.root;
    remove_folder(&root, &w.worktree)?;
    for branch in w.earlier.iter().chain([&w.branch]) {
        if !now.kept.contains(branch) {
            git(&root, &["branch", "-q", "-D", "--", branch])?;
        }
    }
    Ok(match now.kept.is_empty() {
        true => String::new(),
        false => say!(
            "Kept, because of unpushed commits: {}.",
            now.kept.join(", ")
        ),
    })
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn deletes_everything_but_the_main_folder() {
        let dir = crate::tests::temp_dir().canonicalize().unwrap();
        let main = dir.join("mainrepo");
        fs::create_dir_all(main.join("node_modules/a")).unwrap();
        fs::write(main.join("node_modules/a/i.js"), "original").unwrap();
        fs::write(main.join(".gitignore"), "node_modules\n.env\n").unwrap();
        fs::write(main.join("package.json"), "{}").unwrap();
        fs::write(main.join(".env"), "SECRET").unwrap();
        git(&main, &["init", "-q", "-b", "main"]).unwrap();
        git(&main, &["add", "."]).unwrap();
        let user = [
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
        ];
        git(&main, &[&user[..], &["commit", "-qm", "first"]].concat()).unwrap();
        let w = Worker {
            project: main.clone(),
            branch: "mandor/one".into(),
            worktree: dir.join("worktrees/mainrepo/one"),
            ..Default::default()
        };
        crate::worker::create_worktree(&repo(&main).unwrap(), &w).unwrap();
        crate::worker::packages::prepare(&main, &w.worktree).unwrap();
        // Files unknown to git, and a folder that refuses to be deleted.
        fs::write(w.worktree.join("new"), "x").unwrap();
        let locked = w.worktree.join("node_modules/locked");
        fs::create_dir_all(&locked).unwrap();
        fs::write(locked.join("x"), "x").unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();

        remove(&w, &State::read(&w).unwrap()).unwrap();
        assert!(!dir.join("worktrees/mainrepo").exists());
        let list = git(&main, &["worktree", "list"]).unwrap();
        assert_eq!(list.lines().count(), 1, "{list}");
        assert_eq!(git(&main, &["branch", "--list", "mandor/*"]).unwrap(), "");
        let package = fs::read_to_string(main.join("node_modules/a/i.js"));
        assert_eq!(package.unwrap(), "original");
        assert_eq!(fs::read_to_string(main.join(".env")).unwrap(), "SECRET");
    }
}
