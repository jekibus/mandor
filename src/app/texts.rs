//! The delay before searching, and the file content search in the FIND popup.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::sleep;
use std::time::Duration;

use super::{App, Popup};
use crate::files::{Hit, Place, grep};
use crate::search::{Kind, Search};

/// Anything shorter matches almost every line.
pub(super) const SHORTEST: usize = 3;
/// Every search waits until the user has stopped typing for this long.
const PAUSE: Duration = Duration::from_millis(300);

#[derive(Default)]
pub struct Texts {
    /// The latest search. Older ones are cancelled.
    turn: Arc<AtomicU64>,
    pub(super) asked: Option<(Place, String)>,
    pub(super) hits: Vec<Hit>,
    busy: bool,
}

impl App {
    /// The text to look for in files. Empty if it is still too short.
    pub(super) fn text_query(&self) -> Option<String> {
        let Some(Popup::Search(search)) = self.popups.last() else {
            return None;
        };
        let query = search.query.applied().trim();
        let long = query.chars().count() >= SHORTEST;
        let files = matches!(search.kind, Kind::Open | Kind::File);
        (long && files).then(|| query.to_string())
    }

    /// Called on every draw. New typing is used after the delay, unless there is
    /// something even newer. Applies to the FIND popup and the folder picker.
    pub(super) fn debounce(&mut self) {
        let typed = match self.popups.last_mut() {
            Some(Popup::Search(search)) => search.query.typed(),
            Some(Popup::Form(form)) => form.browser.as_mut().and_then(|b| b.query.typed()),
            _ => None,
        };
        let Some(edit) = typed else {
            return;
        };
        self.work(
            || sleep(PAUSE),
            move |app, ()| match app.popups.last_mut() {
                Some(Popup::Search(s)) if s.query.is_latest(edit) => s.apply(),
                Some(Popup::Form(form)) => {
                    let browser = form.browser.as_mut();
                    if let Some(b) = browser.filter(|b| b.query.is_latest(edit)) {
                        b.apply();
                    }
                }
                _ => {}
            },
        );
    }

    /// Called on every draw. Only does work when the search text changed.
    pub(super) fn search_texts(&mut self) {
        let asked = self.text_query().zip(self.place()).map(|(q, p)| (p, q));
        if asked != self.texts.asked {
            let turn = self.texts.turn.fetch_add(1, Ordering::Relaxed) + 1;
            self.texts.asked = asked.clone();
            self.texts.hits.clear();
            self.texts.busy = asked.is_some();
            if let Some((place, query)) = asked {
                let latest = self.texts.turn.clone();
                let job = move || {
                    let current = latest.load(Ordering::Relaxed) == turn;
                    current.then(|| grep(&place.dir, &query))
                };
                self.work(job, move |app, found| {
                    if app.texts.turn.load(Ordering::Relaxed) == turn {
                        app.texts.busy = false;
                        app.texts.hits = found.and_then(Result::ok).unwrap_or_default();
                    }
                });
            }
        }
        let busy = self.texts.busy;
        if let Some(Popup::Search(Search { busy: shown, .. })) = self.popups.last_mut() {
            *shown = busy;
        }
    }
}
