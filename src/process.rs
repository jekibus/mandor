//! Tracks all descendant processes of sessions, and stops them when the app closes.
//!
//! Claude can run processes in their own group or session (dev servers, `nohup`),
//! so sending a signal to the main process group is not enough.

mod list;
mod saved;
mod stop;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use self::list::{marked_pids, snapshot};
pub use self::saved::clean_old;
pub use self::stop::{stop_all, stop_owner, tree};

/// Marker environment variable, inherited by all descendants of a session.
///
/// macOS hides the variables of Apple's own programs. Those are recognised by their
/// terminal session. One only escapes if it creates its own session and leaves its
/// parent before the regular scan sees it.
pub const MARKER: &str = "MANDOR_INSTANCE";

/// This program, to start it again. Linux changes the name when an update has replaced the file
/// while it runs. The new one is in the same place.
pub fn program() -> std::io::Result<PathBuf> {
    std::env::current_exe().map(updated)
}

fn updated(path: PathBuf) -> PathBuf {
    let old = path.to_str().and_then(|p| p.strip_suffix(" (deleted)"));
    old.map(PathBuf::from).unwrap_or(path)
}

/// Worker ID, or empty for what does not belong to a worker.
type Owner = String;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Proc {
    pid: i32,
    ppid: i32,
    pgid: i32,
    /// Terminal session. Stays the same even after the parent has stopped.
    sid: i32,
    /// Start time, to tell apart a PID that was reused by another process.
    start: String,
}

pub struct Tracker {
    me: i32,
    marker: String,
    roots: HashMap<i32, Owner>,
    known: HashMap<i32, (Proc, Owner)>,
    /// Terminal sessions started by tracked processes.
    sids: HashMap<i32, Owner>,
    /// Mandor's own process, for the record on file.
    mandor: Option<Proc>,
    /// Content of the last record.
    written: String,
}

impl Tracker {
    pub fn new() -> Self {
        let me = std::process::id() as i32;
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        Self {
            me,
            marker: format!("{me}-{nanos}"),
            roots: HashMap::new(),
            known: HashMap::new(),
            sids: HashMap::new(),
            mandor: None,
            written: String::new(),
        }
    }

    pub fn marker(&self) -> &str {
        &self.marker
    }

    pub fn add_root(&mut self, pid: u32, owner: &str) {
        self.roots.insert(pid as i32, owner.into());
        self.sids.insert(pid as i32, owner.into());
    }

    fn owned(&self, owner: &str) -> Vec<i32> {
        let known = self.known.values().filter(|(_, o)| o == owner);
        known.map(|(p, _)| p.pid).collect()
    }

    /// Update the descendant list from the current process list.
    pub fn refresh(&mut self) -> bool {
        let Some(procs) = snapshot() else {
            return false;
        };
        self.update(&procs);
        true
    }

    fn update(&mut self, procs: &[Proc]) {
        self.mandor = procs.iter().find(|p| p.pid == self.me).cloned();
        let groups = self.known.values().map(|(p, owner)| (p.pgid, owner));
        let groups: HashMap<i32, &Owner> = groups.collect();
        let owner = |p: &Proc| {
            let known = self.known.get(&p.pid).filter(|(k, _)| k.start == p.start);
            let root = self.roots.get(&p.pid).filter(|_| p.ppid == self.me);
            let owner = known.map(|(_, owner)| owner).or(root);
            let owner = owner.or_else(|| groups.get(&p.pgid).copied());
            owner.or_else(|| self.sids.get(&p.sid)).cloned()
        };
        let ours = procs.iter().filter(|p| p.pid != self.me);
        let ours = ours.filter_map(|p| Some((p.pid, (p.clone(), owner(p)?))));
        let mut live: HashMap<i32, (Proc, Owner)> = ours.collect();
        loop {
            let before = live.len();
            for p in procs {
                let parent = live.get(&p.ppid).map(|(_, owner)| owner.clone());
                if let Some(owner) = parent.filter(|_| p.pid != self.me) {
                    live.entry(p.pid).or_insert_with(|| (p.clone(), owner));
                }
            }
            if live.len() == before {
                break;
            }
        }
        self.known = live;
        // The number of an empty session can be reused by another program.
        let used: HashSet<i32> = procs.iter().map(|p| p.sid).collect();
        self.sids.retain(|sid, _| used.contains(sid));
        let leaders = self.known.values().filter(|(p, _)| p.sid == p.pid);
        self.sids
            .extend(leaders.map(|(p, owner)| (p.pid, owner.clone())));
    }

    /// Add processes that left their parent, recognised by their marker.
    fn adopt_marked(&mut self) {
        self.adopt(&format!("{MARKER}={}", self.marker), "");
    }

    /// `needle` is an environment variable inherited by the process.
    fn adopt(&mut self, needle: &str, owner: &str) {
        let Some(procs) = snapshot() else { return };
        let marked = marked_pids(needle);
        for p in procs {
            if p.pid != self.me && marked.contains(&p.pid) {
                self.known.entry(p.pid).or_insert((p, owner.into()));
            }
        }
    }

    fn signal(&self, sig: i32) {
        for pid in self.known.keys() {
            unsafe { libc::kill(*pid, sig) };
        }
    }

    /// Stop all processes: politely first, then by force. Returns the PIDs that are left.
    pub fn shutdown(&mut self) -> Vec<i32> {
        if !self.refresh() {
            // `ps` failed: at least stop the main process group of each session.
            for sig in [libc::SIGHUP, libc::SIGKILL] {
                for pid in self.roots.keys() {
                    unsafe { libc::killpg(*pid, sig) };
                }
                sleep(Duration::from_millis(500));
            }
            return Vec::new();
        }
        self.adopt_marked();
        self.signal(libc::SIGHUP);
        self.signal(libc::SIGTERM);
        if self.wait_gone(Duration::from_secs(3), None) {
            self.adopt_marked();
        }
        self.wait_gone(Duration::from_secs(2), Some(libc::SIGKILL));
        self.known.keys().copied().collect()
    }

    fn wait_gone(&mut self, limit: Duration, sig: Option<i32>) -> bool {
        let deadline = Instant::now() + limit;
        while !self.known.is_empty() && Instant::now() < deadline {
            if let Some(sig) = sig {
                self.signal(sig);
            }
            sleep(Duration::from_millis(100));
            self.refresh();
        }
        self.known.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::list::parse;
    use super::*;

    fn tracker(root: i32) -> Tracker {
        let mut t = Tracker::new();
        t.me = 100;
        t.add_root(root as u32, "w1");
        t
    }

    #[test]
    fn finds_this_program_after_an_update() {
        assert_eq!(
            updated("/a b/mandor (deleted)".into()),
            PathBuf::from("/a b/mandor")
        );
        assert_eq!(updated("/a/mandor".into()), PathBuf::from("/a/mandor"));
        assert!(program().unwrap().exists());
    }

    #[test]
    fn parse_skips_zombies() {
        let p =
            parse("  10 1 10 Ss Mon Dec 29 13:00:00 2026\n 11 10 10 Z Mon Dec 29 13:00:01 2026");
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].start, "Mon Dec 29 13:00:00 2026");
    }

    #[test]
    fn keeps_orphans_but_not_strangers() {
        let mut t = tracker(200);
        t.update(&parse(
            "200 100 200 S a\n201 200 201 S b\n202 201 201 S c\n300 1 300 S d",
        ));
        assert_eq!(t.known.len(), 3);
        // 201 dies, 202 becomes an orphan, 203 is born in the same group.
        t.update(&parse(
            "200 100 200 S a\n202 1 201 S c\n203 1 201 S e\n300 1 300 S d",
        ));
        let mut pids: Vec<_> = t.known.keys().copied().collect();
        pids.sort();
        assert_eq!(pids, [200, 202, 203]);
    }

    #[test]
    fn ignores_reused_pid() {
        let mut t = tracker(200);
        t.update(&parse("200 100 200 S a"));
        t.update(&parse("200 1 999 S new"));
        assert!(t.known.is_empty());
    }

    #[test]
    fn keeps_programs_that_left_their_parent() {
        let mut t = tracker(200);
        let procs = |text: &str, sids: &[i32]| -> Vec<Proc> {
            let procs = parse(text).into_iter().zip(sids);
            procs.map(|(p, sid)| Proc { sid: *sid, ..p }).collect()
        };
        t.update(&procs("200 100 200 S a", &[200]));
        // Born and orphaned between two scans, in its own group.
        t.update(&procs("201 1 199 S b\n300 1 300 S c", &[200, 300]));
        assert_eq!(t.owned("w1"), [201]);
        // The session is empty, then its number is used by another program.
        t.update(&procs("300 1 300 S c", &[300]));
        t.update(&procs("200 1 200 S new\n300 1 300 S c", &[200, 300]));
        assert!(t.known.is_empty());
    }
}
