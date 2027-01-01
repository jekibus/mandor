//! Committing and discarding changes, only for the files the user picked.

use std::fs;

use anyhow::{Context, Result, bail};

use super::{Doing, Runner};
use crate::language::say;
use crate::text::now;

const FROM: [&str; 2] = ["--pathspec-from-file=-", "--pathspec-file-nul"];

impl Runner {
    /// A command for a list of files. Names are used as they are, not as patterns.
    fn on(&self, args: &[&str], paths: &[String]) -> Result<String> {
        let args = [&["--literal-pathspecs"], args, &FROM[..]].concat();
        self.git_with(&args, &paths.join("\0"))
    }

    pub(super) fn commit(&self, paths: &[String], message: &str) -> Result<String> {
        let add = |paths: &[String]| -> Result<()> {
            if !paths.is_empty() {
                self.on(&["add", "-A"], paths)?;
            }
            Ok(())
        };
        let message = message.trim();
        match self.doing() {
            None if message.is_empty() => bail!("the commit message is empty"),
            None if paths.is_empty() => bail!("no files are checked"),
            None => {
                add(paths)?;
                // Only the checked ones, even if other files are already staged.
                self.on(&["commit", "-q", "-m", message, "--only"], paths)?;
            }
            Some(what @ (Doing::Rebase | Doing::CherryPick)) => {
                bail!("finish the {} in a terminal, or ABORT it", what.name());
            }
            Some(_) => {
                let mut all = self.conflicts()?;
                for path in &all {
                    let text = fs::read(self.dir.join(path)).unwrap_or_default();
                    let text = String::from_utf8_lossy(&text);
                    if text.lines().any(|l| l.starts_with("<<<<<<< ")) {
                        bail!("{path} still has conflict marks");
                    }
                }
                all.extend(paths.iter().cloned());
                add(&all)?;
                match message.is_empty() {
                    true => self.git(&["commit", "-q", "--no-edit"])?,
                    false => self.git(&["commit", "-q", "-m", message])?,
                };
            }
        }
        let head = self.git(&["log", "-1", "--format=%h %s"])?;
        Ok(say!("Committed {}", head.trim()))
    }

    /// Files in the last commit are restored. New files move to `trash`.
    pub(super) fn discard(&self, paths: &[String]) -> Result<String> {
        if paths.is_empty() {
            bail!("no files are checked");
        }
        let known = self.git(&["ls-tree", "-r", "-z", "--name-only", "HEAD"])?;
        let known: std::collections::HashSet<&str> = known.split('\0').collect();
        let (old, new): (Vec<String>, Vec<String>) = paths
            .iter()
            .cloned()
            .partition(|p| known.contains(p.as_str()));
        if !new.is_empty() {
            let folder = (0..).map(|n| self.trash.join(format!("{}-{n}", now())));
            let mut free = folder.skip_while(|f| f.exists());
            let trash = free.next().context("no free name in the trash")?;
            for path in &new {
                let (from, to) = (self.dir.join(path), trash.join(path));
                // A file that was deleted but is still staged.
                if fs::symlink_metadata(&from).is_err() {
                    continue;
                }
                fs::create_dir_all(to.parent().context("invalid file name")?)?;
                let moved = fs::rename(&from, &to);
                moved.with_context(|| format!("cannot move {path} to the trash"))?;
            }
            self.on(&["rm", "-q", "--cached", "--ignore-unmatch"], &new)?;
        }
        if !old.is_empty() {
            let args = ["restore", "--source=HEAD", "--staged", "--worktree"];
            self.on(&args, &old)?;
        }
        Ok(match paths {
            [one] => say!("Discarded {}.", one),
            all => say!("Discarded {} files.", all.len()),
        })
    }
}
