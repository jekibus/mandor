//! Stops all programs of one worker, while the others keep running.

use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

use super::Tracker;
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
