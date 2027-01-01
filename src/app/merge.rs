//! Merging a PR. Only the user can start and approve it, never through the leader.

use std::path::PathBuf;

use anyhow::Result;
use ratatui::Frame;

use super::App;
use super::popup::Popup;
use crate::github::{Check, Kind};
use crate::language::{self, say, t};
use crate::text::clip;
use crate::view::{self, Buttons};

/// Text width in the confirmation popup.
const WIDTH: usize = 52;

enum Step {
    Checking,
    Ready(Check),
    Merging,
    /// Title and message of the result.
    Done(&'static str, String),
}

pub struct MergePopup {
    project: PathBuf,
    number: u64,
    step: Step,
    pub buttons: Buttons,
}

impl MergePopup {
    pub fn draw(&mut self, f: &mut Frame) {
        let number = self.number;
        let wait = |what: &str| (say!(" Merge #{} ", number), what.to_string(), "");
        let (title, text, yes) = match &self.step {
            Step::Checking => wait(t("Checking the PR...")),
            Step::Merging => wait(t("Merging...")),
            Step::Ready(check) => {
                let lines: Vec<_> = check.text.iter().map(|l| clip(l, WIDTH)).collect();
                let title = say!(" Merge #{} into {}? ", number, check.base);
                (title, lines.join("\n"), t("[Y MERGE]"))
            }
            Step::Done(title, text) => (format!(" {title} "), text.clone(), ""),
        };
        self.buttons = view::confirm(f, &title, &text, yes);
    }
}

impl App {
    /// The popup is shown while the PR is being checked, so that typing does not land
    /// somewhere else when the confirmation appears.
    pub(super) fn ask_merge(&mut self, project: PathBuf, number: u64) {
        self.popups.push(Popup::Merge(MergePopup {
            project: project.clone(),
            number,
            step: Step::Checking,
            buttons: Buttons::default(),
        }));
        let check = self.github.source.check;
        let job = move || (check(&project, number), project);
        self.work(job, move |app, (result, project)| {
            // A result for a popup that was already closed is dropped.
            let waits = |p: &&mut MergePopup| matches!(p.step, Step::Checking);
            if let Some(popup) = app.merge_popup(&project, number).filter(waits) {
                popup.step = match result {
                    Ok(check) => Step::Ready(check),
                    Err(e) => Step::Done(t("Cannot merge"), language::error(&e)),
                };
            }
        });
    }

    fn merge_popup(&mut self, project: &PathBuf, number: u64) -> Option<&mut MergePopup> {
        self.popups.iter_mut().find_map(|p| match p {
            Popup::Merge(p) if p.number == number && p.project == *project => Some(p),
            _ => None,
        })
    }

    /// The user pressed [Y MERGE]. Nothing happens until the check is done.
    pub(super) fn confirm_merge(&mut self) {
        let Some(Popup::Merge(popup)) = self.popups.last_mut() else {
            return;
        };
        let Step::Ready(check) = &popup.step else {
            return;
        };
        let (check, project) = (check.clone(), popup.project.clone());
        popup.step = Step::Merging;
        let merge = self.github.source.merge;
        let job = move || (merge(&project, &check), check, project);
        self.work(job, |app, (result, check, project)| {
            app.merged(&result, &check, &project);
        });
    }

    fn merged(&mut self, result: &Result<()>, check: &Check, project: &PathBuf) {
        let number = check.number;
        let page = (project.clone(), Kind::Prs);
        self.load(&page);
        match (result, self.merge_popup(project, number)) {
            (Ok(()), Some(popup)) => {
                let text = say!("PR #{} is merged into {}.", number, check.base);
                popup.step = Step::Done(t("Merged"), text);
            }
            (Err(e), Some(popup)) => popup.step = Step::Done(t("Not merged"), language::error(e)),
            // The popup was closed, but a failure must still be visible.
            (Err(e), None) => self.notice(&anyhow::anyhow!("PR #{number}: {}", language::error(e))),
            (Ok(()), None) => {}
        }
    }
}
