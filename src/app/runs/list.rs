//! The RUN part of the `[DETAILS]` tab. Running commands come first, so their `[STOP]` is found
//! quickly.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ratatui::style::Stylize;
use ratatui::text::Line;

use super::App;
use crate::details::{Click, Page};
use crate::language::{say, t};
use crate::run::{Run, State};

/// The most commands shown before `[MORE]`. Running ones are always shown.
const SHOWN: usize = 6;
/// A second click on `[START]` must not start the command that just moved to its place.
const SETTLE: Duration = Duration::from_secs(1);

type Place = (PathBuf, String);

#[derive(Default)]
pub(in crate::app) struct RunList {
    leader: String,
    /// What is shown, from top to bottom.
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
            // Empty after `[MORE]` or `[LESS]`, where the user expects other lines.
            if !self.order.is_empty() {
                self.moved = Some(Instant::now());
            }
            self.order = order;
        }
    }

    pub(in crate::app) fn settled(&self) -> bool {
        self.moved.is_none_or(|at| at.elapsed() >= SETTLE)
    }

    pub(in crate::app) fn toggle(&mut self) {
        self.all = !self.all;
        self.order.clear();
    }
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

impl App {
    /// Commands the user approved for the projects of this leader, below the name of their project if
    /// there are several.
    pub(in crate::app) fn runs_part(&mut self, page: &mut Page, leader: &str) {
        let mut groups = Vec::new();
        for path in self.store.projects(leader) {
            let state = |r: &Run| self.run_state(&path, &r.name);
            let runs = self.store.runs(&path).iter();
            let mut runs: Vec<_> = runs.map(|r| (state(r), r.clone())).collect();
            // The others keep the order in which they were added.
            runs.sort_by_key(|(state, _)| *state != State::Running);
            if !runs.is_empty() {
                groups.push((path, runs));
            }
        }
        let running = |(state, _): &(State, Run)| *state == State::Running;
        // The running ones of a project are at its top.
        groups.sort_by_key(|(_, runs)| !running(&runs[0]));
        let several = groups.len() > 1;

        let all = groups.iter().flat_map(|(_, runs)| runs);
        let total = all.clone().count();
        let active = all.filter(|r| running(r)).count();
        let few = active.max(SHOWN);
        match (total > few, self.details.runs.all) {
            (false, _) => page.title(t("RUN")),
            (true, true) => page.head(t("RUN"), t("[LESS]"), Click::Runs),
            (true, false) => {
                page.head(&say!("RUN {} of {}", few, total), t("[MORE]"), Click::Runs);
                let mut room = few - active;
                for (_, runs) in &mut groups {
                    runs.retain(|r| {
                        let fits = running(r) || room > 0;
                        room -= usize::from(fits && !running(r));
                        fits
                    });
                }
            }
        }
        if total == 0 {
            page.line(Line::from(t("Ask the leader to add commands.")).dim());
        }
        let mut order = Vec::new();
        for (path, runs) in groups {
            if several && !runs.is_empty() {
                page.group(&name(&path));
            }
            for (state, run) in runs {
                page.run(&run, state, &path);
                order.push((path.clone(), run.name));
            }
        }
        self.details.runs.update(leader, order);
    }
}
