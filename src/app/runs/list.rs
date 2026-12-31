//! The RUN part of the `[DETAILS]` tab. Running commands come first, so their `[STOP]` is found
//! quickly.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ratatui::style::Stylize;
use ratatui::text::Line;

use super::App;
use crate::details::Page;
use crate::run::State;

/// The most commands shown before `[MORE]`. Running ones are always shown.
const SHOWN: usize = 6;
/// A second click on `[START]` must not start the command that just moved to its place.
const SETTLE: Duration = Duration::from_secs(1);

type Place = (PathBuf, String);

#[derive(Default)]
pub(in crate::app) struct RunList {
    leader: String,
    order: Vec<Place>,
    /// Lines moved under the mouse.
    moved: Option<Instant>,
    /// Also the ones after `[MORE]`.
    all: bool,
}

impl RunList {
    fn update(&mut self, leader: &str, order: Vec<Place>) {
        if self.leader != leader {
            *self = Self {
                leader: leader.into(),
                order,
                ..Self::default()
            };
        } else if self.order != order {
            (self.order, self.moved) = (order, Some(Instant::now()));
        }
    }

    pub(in crate::app) fn settled(&self) -> bool {
        self.moved.is_none_or(|at| at.elapsed() >= SETTLE)
    }

    pub(in crate::app) fn toggle(&mut self) {
        self.all = !self.all;
    }
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

impl App {
    /// Commands the user approved for the projects of this leader.
    pub(in crate::app) fn runs_part(&mut self, page: &mut Page, leader: &str) {
        let projects = self.store.projects(leader);
        let used = projects.iter().filter(|p| !self.store.runs(p).is_empty());
        let several = used.count() > 1;
        let mut runs = Vec::new();
        for path in &projects {
            for run in self.store.runs(path) {
                let state = self.run_state(path, &run.name);
                runs.push((state, (path.clone(), run.name.clone())));
            }
        }
        // The others keep the order in which they were added.
        runs.sort_by_key(|(state, _)| *state != State::Running);
        let list = &mut self.details.runs;
        list.update(
            leader,
            runs.iter().map(|(_, place)| place.clone()).collect(),
        );

        let running = runs.iter().filter(|(state, _)| *state == State::Running);
        let (total, few) = (runs.len(), running.count().max(SHOWN));
        match (total > few, list.all) {
            (false, _) => page.title("RUN"),
            (true, true) => page.fold("RUN", "[LESS]"),
            (true, false) => {
                page.fold(&format!("RUN {few} of {total}"), "[MORE]");
                runs.truncate(few);
            }
        }
        if runs.is_empty() {
            page.line(Line::from("Ask the leader to add commands.").dim());
        }
        for (state, (path, run)) in runs {
            let label = match several {
                true => format!("{}/{run}", name(&path)),
                false => run.clone(),
            };
            page.run(&label, state, &path, &run);
        }
    }
}
