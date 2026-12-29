//! Stores unsaved text, so that it is still there after the session closes.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use super::App;
use super::center::SHELL;
use crate::desk::{Desk, FileTab, Tab};
use crate::drafts;
use crate::files::{Doc, Mode, Viewer};

/// At most this much typing is lost if Mandor dies suddenly.
const PAUSE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub struct Kept {
    /// The marker last stored for each session.
    marks: HashMap<String, u64>,
    last: Option<Instant>,
}

fn unsaved(desk: &Desk) -> impl Iterator<Item = &FileTab> {
    let files = desk.files().map(|(_, _, file)| file);
    files.filter(|f| f.viewer.doc.dirty())
}

impl App {
    /// Called on every draw. Only writes when something changed.
    pub(super) fn keep_drafts(&mut self) {
        if self.kept.last.is_none_or(|t| t.elapsed() >= PAUSE) {
            self.flush();
        }
    }

    pub fn flush(&mut self) {
        self.kept.last = Some(Instant::now());
        let mut errors = Vec::new();
        for (key, desk) in &self.center.desks {
            // A nameless session cannot be reopened.
            if key.starts_with(SHELL) {
                continue;
            }
            let mut mark = DefaultHasher::new();
            for f in unsaved(desk) {
                (f.key, f.viewer.doc.editor.version).hash(&mut mark);
            }
            let mark = Some(mark.finish());
            if self.kept.marks.get(key).copied() == mark {
                continue;
            }
            let draft = |f: &FileTab| f.viewer.doc.draft(&f.viewer.place, &f.viewer.path);
            let all: Vec<_> = unsaved(desk).map(draft).collect();
            errors.extend(drafts::store(self.store.base(), key, &all).err());
            self.kept.marks.extend(mark.map(|m| (key.clone(), m)));
        }
        errors.iter().for_each(|e| self.notice(e));
    }

    /// The first tabs of a session: text that was left unsaved appears again.
    pub(super) fn restored(&mut self, key: &str) -> Desk {
        let mut desk = Desk::default();
        if key.starts_with(SHELL) {
            return desk;
        }
        match drafts::load(self.store.base(), key) {
            Ok(all) => {
                for draft in all {
                    let (place, path) = (draft.place.clone(), draft.path.clone());
                    let mut viewer = Viewer::new(place, path, Mode::Full);
                    viewer.doc = Doc::restore(&draft);
                    desk.add(Tab::File(Box::new(FileTab::new(viewer))));
                }
            }
            Err(e) => self.notice(&e),
        }
        desk
    }

    /// Number of unsaved files, including those of closed sessions.
    pub(super) fn count_unsaved(&self, key: &str) -> usize {
        match self.center.desks.get(key) {
            Some(desk) => unsaved(desk).count(),
            None => drafts::load(self.store.base(), key).map_or(0, |all| all.len()),
        }
    }

    pub(super) fn all_unsaved(&self) -> usize {
        let desks = self.center.desks.values();
        desks.map(|d| unsaved(d).count()).sum()
    }

    /// The session is deleted, so its drafts are too.
    pub(super) fn forget_drafts(&mut self, key: &str) {
        self.center.desks.remove(key);
        self.kept.marks.remove(key);
        if let Err(e) = drafts::forget(self.store.base(), key) {
            self.notice(&e);
        }
    }
}
