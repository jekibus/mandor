//! Reads the process list from `ps`.

use std::collections::HashSet;
use std::process::Command;

use super::Proc;

fn session_of(pid: i32) -> i32 {
    unsafe { libc::getsid(pid) }
}

pub fn snapshot() -> Option<Vec<Proc>> {
    let out = Command::new("ps")
        .env("LC_ALL", "C")
        .args(["-axo", "pid=,ppid=,pgid=,stat=,lstart="])
        .output()
        .ok()?;
    let mut procs = parse(&String::from_utf8_lossy(&out.stdout));
    for p in &mut procs {
        p.sid = session_of(p.pid);
    }
    (!procs.is_empty()).then_some(procs)
}

pub fn parse(text: &str) -> Vec<Proc> {
    text.lines()
        .filter_map(|line| {
            let mut w = line.split_whitespace();
            let pid = w.next()?.parse().ok()?;
            let ppid = w.next()?.parse().ok()?;
            let pgid = w.next()?.parse().ok()?;
            // Zombies have already stopped, their parent only has to clean them up.
            if w.next()?.starts_with('Z') {
                return None;
            }
            let start = w.collect::<Vec<_>>().join(" ");
            Some(Proc {
                pid,
                ppid,
                pgid,
                sid: 0,
                start,
            })
        })
        .collect()
}

pub fn marked_pids(needle: &str) -> HashSet<i32> {
    let args: &[&str] = if cfg!(target_os = "macos") {
        &["-axEww", "-o", "pid=,command="]
    } else {
        &["axeww", "-o", "pid=,command="]
    };
    let Ok(out) = Command::new("ps").args(args).output() else {
        return HashSet::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| l.contains(needle))
        .filter_map(|l| l.split_whitespace().next()?.parse().ok())
        .collect()
}
