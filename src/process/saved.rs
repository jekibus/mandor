//! Process records on file, so that leftovers can be cleaned up after Mandor dies suddenly.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{Owner, Proc, Tracker, snapshot};

#[derive(Serialize, Deserialize)]
struct Saved {
    mandor: Proc,
    marker: String,
    known: Vec<(Proc, Owner)>,
    sids: Vec<i32>,
}

impl Tracker {
    /// Save if changed. Called after `refresh`.
    pub fn save(&mut self, run: &Path) {
        let Some(mandor) = self.mandor.clone() else {
            return;
        };
        let mut known: Vec<_> = self.known.values().cloned().collect();
        known.sort_unstable_by_key(|(p, _)| p.pid);
        let mut sids: Vec<_> = self.sids.keys().copied().collect();
        sids.sort_unstable();
        let marker = self.marker.clone();
        let saved = Saved {
            mandor,
            marker,
            known,
            sids,
        };
        let text = serde_json::to_string(&saved).unwrap_or_default();
        if text == self.written {
            return;
        }
        let file = run.join(format!("{}.json", self.me));
        let new = file.with_extension("json.new");
        if fs::write(&new, &text).is_ok() && fs::rename(&new, &file).is_ok() {
            self.written = text;
        }
    }

    /// Everything has stopped, so the record is no longer needed.
    pub fn forget(&self, run: &Path) {
        let _ = fs::remove_file(run.join(format!("{}.json", self.me)));
    }
}

/// Stop what is left of a Mandor that died suddenly. Another running Mandor is not touched.
pub fn clean_old(run: &Path) {
    let files = fs::read_dir(run).into_iter().flatten().flatten();
    let files = files.map(|e| e.path());
    for file in files.filter(|p| p.extension().is_some_and(|e| e == "json")) {
        let text = fs::read_to_string(&file).unwrap_or_default();
        let Ok(saved) = serde_json::from_str::<Saved>(&text) else {
            continue;
        };
        let Some(procs) = snapshot() else {
            return;
        };
        let same = |old: &Proc| {
            let mut procs = procs.iter();
            procs.any(|p| p.pid == old.pid && p.start == old.start)
        };
        if same(&saved.mandor) {
            continue;
        }
        let mut tracker = Tracker::new();
        tracker.marker = saved.marker;
        // PIDs and session numbers may be in use by other programs, so the start times are compared.
        let known = saved.known.into_iter().filter(|(p, _)| same(p));
        tracker.known = known.map(|(p, owner)| (p.pid, (p, owner))).collect();
        let used: HashSet<i32> = tracker.known.values().map(|(p, _)| p.sid).collect();
        let sids = saved.sids.into_iter().filter(|sid| used.contains(sid));
        tracker.sids = sids.map(|sid| (sid, Owner::default())).collect();
        if tracker.shutdown().is_empty() {
            let _ = fs::remove_file(&file);
            let _ = fs::remove_file(file.with_extension("sock"));
        }
    }
}
