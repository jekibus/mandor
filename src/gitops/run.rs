//! Runs git commands. Project hooks still run, as if typed in a terminal.

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::{Context, Result, bail};

use super::{Doing, Done, Kind, Op};
use crate::language::{say, t};
use crate::process::Tracker;

/// Output shown on failure, for example from a hook.
const LINES: usize = 12;

#[derive(Clone)]
pub struct Runner {
    pub dir: PathBuf,
    /// So that it stops too when Mandor closes.
    pub tracker: Option<Arc<Mutex<Tracker>>>,
    /// Where discarded new files go, because git has no copy of them.
    pub trash: PathBuf,
    /// The running process group. 0 means none.
    group: Arc<AtomicI32>,
}

impl Runner {
    pub fn new(dir: PathBuf, trash: PathBuf, tracker: Option<Arc<Mutex<Tracker>>>) -> Self {
        Self {
            dir,
            trash,
            tracker,
            group: Arc::default(),
        }
    }

    /// Stopped by the user. Git cleans up its own locks.
    pub fn stop(&self) {
        let group = self.group.load(Ordering::Relaxed);
        if group > 0 {
            unsafe { libc::kill(-group, libc::SIGTERM) };
        }
    }

    pub fn git(&self, args: &[&str]) -> Result<String> {
        self.git_with(args, "")
    }

    pub(super) fn git_with(&self, args: &[&str], input: &str) -> Result<String> {
        let mut command = Command::new("git");
        // A password prompt or editor would break Mandor's screen.
        command
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_EDITOR", "true")
            .env("SSH_ASKPASS", "/usr/bin/false")
            .env("SSH_ASKPASS_REQUIRE", "force")
            .arg("-C")
            .arg(&self.dir)
            .args(args)
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().context("cannot run git")?;
        self.group.store(child.id() as i32, Ordering::Relaxed);
        if let Some(tracker) = &self.tracker {
            let mut tracker = tracker.lock().unwrap_or_else(|e| e.into_inner());
            tracker.add_root(child.id(), "");
        }
        let stdin = child.stdin.take();
        let input = input.to_string();
        // In its own thread, so that they do not wait for each other when there is a lot of output.
        let writer = thread::spawn(move || {
            stdin.map(|mut stdin| stdin.write_all(input.as_bytes()));
        });
        let out = child.wait_with_output();
        self.group.store(0, Ordering::Relaxed);
        let _ = writer.join();
        let out = out?;
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        if !out.status.success() {
            let all = format!("{text}\n{}", String::from_utf8_lossy(&out.stderr));
            let clean = |l: &str| l.chars().filter(|c| !c.is_control()).collect::<String>();
            let lines: Vec<_> = all.lines().filter(|l| !l.trim().is_empty()).collect();
            let last = lines.iter().skip(lines.len().saturating_sub(LINES));
            let last: Vec<_> = last.map(|l| clean(l)).collect();
            match last.is_empty() {
                true => bail!("git was stopped"),
                false => bail!("{}", last.join("\n")),
            }
        }
        Ok(text)
    }

    pub(super) fn has(&self, name: &str) -> bool {
        self.git(&["show-ref", "--verify", "--quiet", name]).is_ok()
    }

    /// The branch that is checked out.
    pub fn branch(&self) -> Option<String> {
        let name = self.git(&["symbolic-ref", "-q", "--short", "HEAD"]).ok()?;
        Some(name.trim().into())
    }

    pub fn count(&self, args: &[&str]) -> Result<usize> {
        let args = [&["rev-list", "--count"], args].concat();
        Ok(self.git(&args)?.trim().parse()?)
    }

    pub fn dirty(&self) -> Result<usize> {
        let text = self.git(&["status", "--porcelain", "--untracked-files=all"])?;
        Ok(text.lines().count())
    }

    pub fn doing(&self) -> Option<Doing> {
        let dir = self.git(&["rev-parse", "--absolute-git-dir"]).ok()?;
        doing(dir.trim().as_ref())
    }

    /// Run it. A conflict is not a failure: the user resolves it.
    pub fn run(&self, op: &Op) -> Result<Done> {
        let text = match op {
            Op::Fetch => {
                self.git(&["fetch"])?;
                t("Fetched.").into()
            }
            Op::Pull => return self.pull(),
            Op::Push(target) => {
                let remote = self.remote(target);
                let name = target.full();
                let spec = format!("{name}:{name}");
                match target.kind {
                    Kind::Tag => self.git(&["push", &remote, &spec])?,
                    _ => self.git(&["push", "-u", &remote, &spec])?,
                };
                say!("Pushed {} to {}.", target.name, remote)
            }
            Op::Merge(from) => {
                let kind = match from.kind {
                    Kind::Local => "branch",
                    Kind::Remote => "remote-tracking branch",
                    Kind::Tag => "tag",
                };
                let into = self.branch().unwrap_or("HEAD".into());
                let note = format!("Merge {kind} '{}' into {into}", from.name);
                let done = self.git(&["merge", "-m", &note, &from.full()]);
                return self.settled(done, say!("Merged {}.", from.name));
            }
            Op::Switch(to) => self.switch(to)?,
            Op::Revert(id) => {
                let mut args = vec!["revert", "--no-edit"];
                if self.parents(id)? > 1 {
                    args.extend(["-m", "1"]);
                }
                args.push(id);
                return self.settled(self.git(&args), say!("Reverted {}.", id));
            }
            Op::Soft(id) => {
                self.git(&["reset", "--soft", id])?;
                say!("Soft reset to {}.", id)
            }
            Op::Hard(id) => {
                let stashed = self.dirty()? > 0;
                if stashed {
                    // If this fails, the reset does not run.
                    let note = format!("pre-reset {id}");
                    let args = ["stash", "push", "--include-untracked", "-m", &note];
                    let result = self.git(&args);
                    result.context("nothing was reset, because the stash failed")?;
                }
                self.git(&["reset", "--hard", id])?;
                match stashed {
                    true => say!("Hard reset to {}, changes are in git stash.", id),
                    false => say!("Hard reset to {}.", id),
                }
            }
            Op::Branch(name, id) => {
                self.check_name("heads", name)?;
                self.git(&["branch", "--no-track", name, id])?;
                say!("Created branch {}.", name)
            }
            Op::Tag(name, id) => {
                self.check_name("tags", name)?;
                self.git(&["tag", name, id])?;
                say!("Created tag {}.", name)
            }
            Op::Commit(paths, message) => self.commit(paths, message)?,
            Op::Discard(paths) => self.discard(paths)?,
            Op::Abort(what) => {
                self.git(&[what.name(), "--abort"])?;
                say!("Aborted the {}.", what.name())
            }
        };
        Ok(Done::Text(text))
    }

    pub fn parents(&self, id: &str) -> Result<usize> {
        let line = self.git(&["rev-list", "--parents", "-n", "1", id, "--"])?;
        Ok(line.split_whitespace().count().saturating_sub(1))
    }

    fn check_name(&self, folder: &str, name: &str) -> Result<()> {
        let full = format!("refs/{folder}/{name}");
        let valid = !name.starts_with('-') && self.git(&["check-ref-format", &full]).is_ok();
        if !valid {
            bail!("\"{name}\" cannot be used as a name");
        }
        Ok(())
    }

    pub(super) fn conflicts(&self) -> Result<Vec<String>> {
        let args = ["diff", "--name-only", "--diff-filter=U", "-z"];
        let text = self.git(&args)?;
        let names = text.split('\0').filter(|n| !n.is_empty());
        Ok(names.map(String::from).collect())
    }

    fn settled(&self, result: Result<String>, text: String) -> Result<Done> {
        let Err(e) = result else {
            return Ok(Done::Text(text));
        };
        match self.conflicts() {
            Ok(files) if !files.is_empty() => Ok(Done::Conflict(files)),
            _ => Err(e),
        }
    }
}

/// `dir` is the `.git` folder.
pub fn doing(dir: &std::path::Path) -> Option<Doing> {
    let marks = [
        ("rebase-merge", Doing::Rebase),
        ("rebase-apply", Doing::Rebase),
        ("MERGE_HEAD", Doing::Merge),
        ("REVERT_HEAD", Doing::Revert),
        ("CHERRY_PICK_HEAD", Doing::CherryPick),
    ];
    let mut marks = marks.into_iter();
    marks.find(|(name, _)| dir.join(name).exists()).map(|m| m.1)
}
