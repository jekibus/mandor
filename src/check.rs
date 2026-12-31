//! Runs the project's check command in the worker's folder, before a commit enters the Inbox.

#[cfg_attr(target_os = "macos", path = "check/mac.rs")]
#[cfg_attr(not(target_os = "macos"), path = "check/linux.rs")]
mod cage;

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

const LIMIT: Duration = Duration::from_secs(600);
/// The end of the output, sent to the leader on failure.
const TAIL_BYTES: i64 = 6000;

pub struct Check {
    child: Child,
    /// Cleans up when the check is done.
    _cage: cage::Cage,
    since: Instant,
    /// Temporary folder: `TMPDIR` for the command.
    temp: PathBuf,
    /// Outside the folders the command can write to.
    log: PathBuf,
}

#[derive(Debug, PartialEq)]
pub struct Outcome {
    /// Empty if it passed. Otherwise the reason, for example "exit code 1".
    pub failure: Option<String>,
    pub seconds: u64,
    pub tail: String,
}

/// One line only, because the user must be able to read all of it in the Inbox.
pub fn validate(command: &str) -> Result<String> {
    let command = command.trim();
    if command.is_empty() || command.len() > 500 || command.chars().any(char::is_control) {
        bail!("the command must be one line of at most 500 characters");
    }
    Ok(command.into())
}

impl Check {
    /// `env` is Mandor's process marker, and `hidden` holds logins.
    pub fn start(
        worktree: &Path,
        command: &str,
        hidden: &[PathBuf],
        env: Option<(&str, &str)>,
    ) -> Result<Self> {
        let worktree = worktree.canonicalize()?;
        let name = format!("mandor-check-{}", uuid::Uuid::new_v4());
        let temp = std::env::temp_dir().canonicalize()?.join(name);
        let log = temp.with_extension("log");
        fs::create_dir(&temp)?;
        let output = File::create(&log)?;
        let started =
            cage::command(&worktree, &temp, command, hidden).and_then(|(mut cmd, cage)| {
                cmd.current_dir(&worktree)
                    .env("TMPDIR", &temp)
                    .envs(env)
                    .stdin(Stdio::null())
                    .stdout(output.try_clone()?)
                    .stderr(output);
                // Its own session: with Mandor's terminal it could type into Mandor.
                unsafe {
                    cmd.pre_exec(|| match libc::setsid() {
                        -1 => Err(std::io::Error::last_os_error()),
                        _ => Ok(()),
                    });
                }
                Ok((cmd.spawn().context(cage::NEEDS)?, cage))
            });
        let (child, cage) = started.inspect_err(|_| clean(&temp, &log))?;
        Ok(Self {
            child,
            _cage: cage,
            since: Instant::now(),
            temp,
            log,
        })
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Wait until it finishes, is cancelled, or takes too long.
    pub fn finish(mut self, cancel: &Arc<AtomicBool>) -> Outcome {
        let failure = loop {
            match self.child.try_wait() {
                Ok(Some(status)) if status.success() => break None,
                Ok(Some(status)) => {
                    let code = status.code().map(|c| format!("exit code {c}"));
                    break Some(code.unwrap_or_else(|| "it was stopped".into()));
                }
                Err(e) => break Some(e.to_string()),
                Ok(None) if cancel.load(Ordering::Acquire) => break Some("cancelled".into()),
                Ok(None) if self.since.elapsed() > LIMIT => {
                    break Some(format!(
                        "still running after {} minutes",
                        LIMIT.as_secs() / 60
                    ));
                }
                Ok(None) => sleep(Duration::from_millis(100)),
            }
        };
        // Including programs left behind, for example a test server.
        unsafe { libc::killpg(self.child.id() as i32, libc::SIGKILL) };
        let _ = self.child.wait();
        let seconds = self.since.elapsed().as_secs();
        let tail = tail(&self.log).unwrap_or_default();
        clean(&self.temp, &self.log);
        Outcome {
            failure,
            seconds,
            tail,
        }
    }
}

fn clean(temp: &Path, log: &Path) {
    let _ = fs::remove_dir_all(temp);
    let _ = fs::remove_file(log);
}

/// The end of the output without terminal colour codes.
fn tail(log: &Path) -> Result<String> {
    let mut file = File::open(log)?;
    let start = (file.metadata()?.len() as i64 - TAIL_BYTES).max(0);
    file.seek(SeekFrom::Start(start as u64))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes);
    let mut clean = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => drop(chars.by_ref().find(char::is_ascii_alphabetic)),
            '\n' | '\t' => clean.push(c),
            c if c.is_control() => {}
            c => clean.push(c),
        }
    }
    Ok(clean.trim().into())
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;
    use crate::tests::temp_dir;

    fn run(dir: &Path, command: &str) -> Outcome {
        let check = Check::start(dir, command, &[], None).unwrap();
        check.finish(&Arc::default())
    }

    #[test]
    fn reports_result_and_output() {
        let dir = temp_dir();
        let good = run(&dir, "echo text > result && cp result $TMPDIR/");
        assert_eq!(good.failure, None, "{}", good.tail);
        assert!(dir.join("result").exists());
        let bad = run(&dir, "printf '\\033[31mred\\033[0m\\n'; exit 3");
        assert_eq!(bad.failure.as_deref(), Some("exit code 3"));
        assert_eq!(bad.tail, "red");
        assert!(validate("a\nb").is_err());
        assert_eq!(validate(" bun run check ").unwrap(), "bun run check");
    }

    /// Only attempts that do no harm if the sandbox leaks.
    #[test]
    fn check_cannot_leave_the_worktree() {
        let base = temp_dir().canonicalize().unwrap();
        let dir = base.join("w");
        fs::create_dir_all(dir.join(".git")).unwrap();
        for command in [
            "touch ../leaked",
            "touch .git/leaked",
            "mkdir .claude",
            "mv .git other",
            "touch .mcp.json",
        ] {
            assert!(run(&dir, command).failure.is_some(), "{command}");
        }
        assert!(!base.join("leaked").exists() && dir.join(".git").exists());
        assert!(!dir.join(".claude").exists() && !dir.join(".mcp.json").exists());
        // Sockets outside the worktree, such as Mandor's, cannot be reached.
        let socket = base.join("s");
        let _server = std::os::unix::net::UnixListener::bind(&socket).unwrap();
        let call = format!("nc -w 2 -U {} < /dev/null", socket.display());
        let free = Command::new("/bin/sh").args(["-c", &call]).status();
        assert!(free.unwrap().success(), "works without the sandbox");
        assert!(run(&dir, &call).failure.is_some());
    }

    #[test]
    fn cancelling_stops_everything() {
        let dir = temp_dir();
        let check = Check::start(&dir, "sleep 60 & sleep 60", &[], None).unwrap();
        let group = check.pid() as i32;
        let begin = Instant::now();
        check.finish(&Arc::new(AtomicBool::new(true)));
        assert!(begin.elapsed() < Duration::from_secs(5));
        crate::tests::wait("group stopped", || unsafe { libc::killpg(group, 0) } != 0);
    }
}
