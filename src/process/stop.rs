//! Stops all programs of one worker or session, while the others keep running.

use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

use super::{Proc, Tracker, snapshot};
use crate::session::lock;

const STEP: Duration = Duration::from_millis(100);

/// Politely first, then by force. Returns how many refused to stop.
/// The lock is released between steps, so that the screen does not freeze.
pub fn stop_owner(tracker: &Mutex<Tracker>, owner: &str) -> usize {
    // Those that left their parent are recognised by their environment variable.
    let needle = format!("{}={owner}", crate::command::WORKER);
    let left = || {
        let mut tracker = lock(tracker);
        tracker.refresh();
        tracker.adopt(&needle, owner);
        tracker.owned(owner)
    };
    let send = |pids: &[i32], signal: i32| {
        for pid in pids {
            unsafe { libc::kill(*pid, signal) };
        }
    };
    let pids = left();
    send(&pids, libc::SIGHUP);
    send(&pids, libc::SIGTERM);
    for (limit, signal) in [(3, None), (2, Some(libc::SIGKILL))] {
        let deadline = Instant::now() + Duration::from_secs(limit);
        while Instant::now() < deadline {
            let pids = left();
            if pids.is_empty() {
                return 0;
            }
            if let Some(signal) = signal {
                send(&pids, signal);
            }
            sleep(STEP);
        }
    }
    left().len()
}

/// This program and everything below it now.
pub fn tree(root: u32) -> Vec<Proc> {
    let mut all = snapshot().unwrap_or_default();
    let mut found: Vec<Proc> = Vec::new();
    loop {
        let below = |p: &Proc| {
            // The group and terminal session stay the same if a program left its parent.
            let of = |f: &Proc| [p.ppid, p.pgid, p.sid].contains(&f.pid);
            p.pid == root as i32 || found.iter().any(of)
        };
        let (new, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(below);
        if new.is_empty() {
            return found;
        }
        found.extend(new);
        all = rest;
    }
}

/// Politely first, then by force. Returns how many refused to stop.
pub fn stop_all(procs: &[Proc]) -> usize {
    // The start time is compared, because a number can be reused by another program.
    // `None` if the process list cannot be read.
    let left = || -> Option<Vec<i32>> {
        let now = snapshot()?;
        let same = |p: &&Proc| now.iter().any(|n| n.pid == p.pid && n.start == p.start);
        Some(procs.iter().filter(same).map(|p| p.pid).collect())
    };
    let send = |signal: i32| {
        for pid in left().unwrap_or_default() {
            unsafe { libc::kill(pid, signal) };
        }
    };
    send(libc::SIGHUP);
    send(libc::SIGTERM);
    for (limit, force) in [(3, false), (2, true)] {
        let deadline = Instant::now() + Duration::from_secs(limit);
        while Instant::now() < deadline {
            if left().is_some_and(|l| l.is_empty()) {
                return 0;
            }
            if force {
                send(libc::SIGKILL);
            }
            sleep(STEP);
        }
    }
    left().map_or(procs.len(), |l| l.len())
}
