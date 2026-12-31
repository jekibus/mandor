//! Locks the vault: on command, when Mandor ends, or when nobody uses it.

use std::fs;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};

use super::{OUTSIDE, Vault, helper, inside};
use crate::background;

/// Arguments of this program.
pub const LOCK: &str = "lock";
pub const LOCK_UNUSED: &str = "--lock-unused";
/// Minutes without work before the vault is locked. For users who want another limit.
const MINUTES: &str = "MANDOR_LOCK_MINUTES";

/// `stop`: also if Mandor is running, which stops all its sessions.
pub fn close(stop: bool) -> Result<()> {
    let Some(vault) = Vault::find() else {
        bail!("there is no vault, create one with: mandor vault");
    };
    if inside() {
        // This terminal is about to be stopped too.
        println!("Locking the vault.");
        close_later(true);
        return Ok(());
    }
    if !vault.mounted() {
        // Also if only a part was closed the last time.
        helper("close")?;
        println!("The vault is locked.");
        return Ok(());
    }
    // This process must not keep the vault open itself.
    std::env::set_current_dir("/")?;
    let _guard = vault.guard()?;
    let base = vault.dir.join(".mandor");
    if background::running(&base) {
        if !stop {
            return Ok(());
        }
        println!("Stopping Mandor and all its sessions.");
        background::stop(&base)?;
    }
    release(&vault.dir);
    helper("close")?;
    println!("The vault is locked.");
    Ok(())
}

/// Stop the programs that still use the vault, such as a shell in another terminal.
fn release(dir: &Path) {
    let steps = [
        (0, Duration::from_secs(2)),
        (libc::SIGHUP, Duration::from_secs(1)),
        (libc::SIGTERM, Duration::from_secs(2)),
        (libc::SIGKILL, Duration::from_secs(2)),
    ];
    for (signal, wait) in steps {
        let deadline = Instant::now() + wait;
        for pid in users(Path::new("/proc"), dir) {
            unsafe { libc::kill(pid, signal) };
        }
        while Instant::now() < deadline {
            if users(Path::new("/proc"), dir).is_empty() {
                return;
            }
            sleep(Duration::from_millis(50));
        }
    }
}

/// Processes with an open file, a program, or their folder in `dir`.
fn users(proc: &Path, dir: &Path) -> Vec<i32> {
    let own = std::process::id() as i32;
    let entries = fs::read_dir(proc).into_iter().flatten().flatten();
    let pids = entries.filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path())));
    let uses = |process: &Path| {
        let names = ["cwd", "exe", "root"].map(|name| process.join(name));
        let open = fs::read_dir(process.join("fd")).into_iter().flatten();
        let mut links = names.into_iter().chain(open.flatten().map(|e| e.path()));
        let inside = |link| fs::read_link(link).is_ok_and(|to| to.starts_with(dir));
        links.any(inside)
            || fs::read_to_string(process.join("maps"))
                .is_ok_and(|maps| maps.contains(&format!(" {}/", dir.display())))
    };
    let pids = pids.filter(|(pid, path): &(i32, _)| *pid != own && uses(path));
    pids.map(|(pid, _)| pid).collect()
}

/// Lock from a process of its own, because the caller is about to end or must be stopped.
pub fn close_later(stop: bool) {
    if !inside() {
        return;
    }
    // Without its file, for example after it was removed, Linux can still start this program again.
    let program = crate::process::program().ok().filter(|p| p.exists());
    let program = program.unwrap_or_else(|| "/proc/self/exe".into());
    let mut lock = Command::new(program);
    lock.arg(if stop { LOCK } else { LOCK_UNUSED });
    // No files or folder of the vault, which would keep it open.
    // It works from outside. Otherwise it would start another one, without end.
    lock.env_remove(OUTSIDE)
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        lock.pre_exec(|| match libc::setsid() {
            -1 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
    let _ = lock.spawn();
}

/// So long before the vault is locked the phone is told.
const WARNING: Duration = Duration::from_secs(10 * 60);

/// Tells when nobody has used Mandor for so long that the vault must be locked.
pub struct Idle {
    limit: Duration,
    since: Option<Instant>,
    done: bool,
    warned: bool,
}

impl Idle {
    pub fn new() -> Self {
        let minutes = std::env::var(MINUTES).ok().and_then(|m| m.parse().ok());
        Self {
            limit: Duration::from_secs(60 * minutes.unwrap_or(60)),
            since: None,
            done: false,
            warned: false,
        }
    }

    /// The minutes that are left, once, shortly before it is time.
    pub fn warn(&mut self, used: bool, now: Instant) -> Option<u64> {
        self.warned &= !used;
        let left = self.limit.checked_sub(now.duration_since(self.since?))?;
        let soon = !used && !self.warned && self.limit > WARNING * 2 && left <= WARNING;
        self.warned |= soon;
        soon.then_some(left.as_secs().div_ceil(60))
    }

    /// `true` once, when it is time. `used`: the user did something, or something works. An open
    /// window does not count, because it may stay open all night.
    pub fn over(&mut self, used: bool, now: Instant) -> bool {
        if used {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        let over = !self.done && now.duration_since(since) >= self.limit;
        self.done |= over;
        over
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_time_without_use_counts() {
        let mut idle = Idle {
            limit: Duration::from_secs(60),
            since: None,
            done: false,
            warned: false,
        };
        let start = Instant::now();
        let mut at = |used, seconds| idle.over(used, start + Duration::from_secs(seconds));
        assert!(!at(false, 0) && !at(false, 59));
        assert!(!at(true, 60), "came back in time");
        assert!(!at(false, 61) && !at(false, 120));
        assert!(at(false, 121));
        assert!(!at(false, 122), "only once");
    }

    #[test]
    fn warns_once_before_locking() {
        let mut idle = Idle {
            limit: Duration::from_secs(3600),
            since: None,
            done: false,
            warned: false,
        };
        let start = Instant::now();
        let mut at = |used, minutes: u64| {
            let now = start + Duration::from_secs(60 * minutes);
            let left = idle.warn(used, now);
            idle.over(used, now);
            left
        };
        assert_eq!([at(false, 0), at(false, 49)], [None, None]);
        assert_eq!([at(false, 50), at(false, 51)], [Some(10), None]);
        assert_eq!(
            [at(true, 52), at(false, 53), at(false, 103)],
            [None, None, Some(10)]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn finds_programs_that_use_the_vault() {
        let dir = crate::tests::temp_dir().canonicalize().unwrap();
        let mut child = Command::new("sleep")
            .arg("60")
            .current_dir(&dir)
            .spawn()
            .unwrap();
        let found = users(Path::new("/proc"), &dir);
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(found, [child.id() as i32]);
    }
}
