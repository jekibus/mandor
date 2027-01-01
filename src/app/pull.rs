//! The user's own PR between two branches, with `[NEW PR]`. Leaders and workers cannot start it.

use std::path::PathBuf;

use anyhow::{Context, Result, anyhow, bail};

use super::{App, Popup};
use crate::github::{Compare, Kind, NewPr, branches, compare};
use crate::gitops::{Runner, Running};
use crate::language::{self, say, t};
use crate::pull::{Answer, Found, PullPopup, Stage};
use crate::search::{Entry, Search, Target};

/// Send the commits the user saw, never forced.
fn push(git: &Runner, pr: &NewPr, seen: &Compare) -> Result<()> {
    let branch = &pr.from;
    let spec = format!("{}:refs/heads/{branch}", seen.head);
    git.git(&["push", "origin", &spec])?;
    // So that PULL works later. Only needed for a new branch, and the push is done anyway.
    let key = format!("branch.{branch}.merge");
    if git.git(&["config", "--get", &key]).is_err() {
        let upstream = format!("--set-upstream-to=origin/{branch}");
        let _ = git.git(&["branch", &upstream, branch]);
    }
    Ok(())
}

impl App {
    fn pull_popup(&mut self, project: &PathBuf) -> Option<&mut PullPopup> {
        self.popups.iter_mut().find_map(|p| match p {
            Popup::Pull(p) if p.project == *project => Some(&mut **p),
            _ => None,
        })
    }

    /// The popup is shown while the branches are fetched.
    pub(super) fn ask_pull(&mut self, project: PathBuf) {
        let popup = PullPopup::new(project.clone());
        self.popups.push(Popup::Pull(Box::new(popup)));
        let last = self.store.last_target(&project);
        let job = move || (branches(&project, last.as_deref()), project);
        self.work(job, |app, (result, project)| {
            let Some(popup) = app.pull_popup(&project) else {
                return;
            };
            if !matches!(popup.stage, Stage::Loading) {
                return;
            }
            match result {
                Ok(found) => {
                    (popup.branches, popup.stage) = (found, Stage::Form);
                    app.compare_pull(project);
                }
                Err(e) => popup.stage = Stage::Done(t(" Cannot create a PR "), language::error(&e)),
            }
        });
    }

    fn compare_pull(&mut self, project: PathBuf) {
        let existing = self.github.source.existing;
        let Some(popup) = self.pull_popup(&project) else {
            return;
        };
        popup.found = Found::Checking;
        let (from, to) = (popup.branches.from.clone(), popup.branches.to.clone());
        let sent = popup.branches.remote.contains(&from);
        let job = move || {
            let found = compare(&project, &from, &to, sent).and_then(|found| {
                match existing(&project, &from, &to)? {
                    Some(n) => bail!("PR #{n} from {from} to {to} is already open."),
                    None => Ok(found),
                }
            });
            (found, project, from, to)
        };
        self.work(job, |app, (found, project, from, to)| {
            let Some(popup) = app.pull_popup(&project) else {
                return;
            };
            // The user may have picked another branch in the meantime.
            if (&popup.branches.from, &popup.branches.to) == (&from, &to) {
                popup.compared(match found {
                    Ok(found) => Found::Ready(found),
                    Err(e) => Found::No(language::error(&e)),
                });
            }
        });
    }

    pub(super) fn pull_answered(&mut self, answer: Answer) {
        let Some(Popup::Pull(popup)) = self.popups.last_mut() else {
            return;
        };
        match answer {
            Answer::Stay => {}
            Answer::Close => self.close_popup(),
            Answer::Pick(field) => {
                popup.picking = field;
                self.popups.push(Popup::Search(Search::pulls()));
            }
            Answer::Create => {
                if let Some((pr, seen)) = popup.ready() {
                    let project = popup.project.clone();
                    self.create_pull(project, pr, seen);
                }
            }
        }
    }

    /// Branches for the side that is being picked. A PR can only go to a branch on GitHub.
    pub(super) fn pull_entries(&self) -> Vec<Entry> {
        let mut popups = self.popups.iter().rev();
        let popup = popups.find_map(|p| match p {
            Popup::Pull(p) => Some(p),
            _ => None,
        });
        let names = popup.map(|p| match p.picking {
            crate::pull::Field::From => &p.branches.all,
            _ => &p.branches.remote,
        });
        let entry = |name: &String| Entry {
            text: name.clone(),
            target: Target::Branch(name.clone()),
        };
        names.into_iter().flatten().map(entry).collect()
    }

    /// `false` if the branch was picked for something else.
    pub(super) fn picked_pull(&mut self, name: &str) -> bool {
        let Some(Popup::Pull(popup)) = self.popups.last_mut() else {
            return false;
        };
        popup.picked(name.into());
        let project = popup.project.clone();
        self.compare_pull(project);
        true
    }

    fn create_pull(&mut self, project: PathBuf, pr: NewPr, seen: Compare) {
        if let Some(text) = self.git.busy(&project) {
            return self.notice(&anyhow!("git is still {text}"));
        }
        if let Some(popup) = self.pull_popup(&project) {
            popup.stage = Stage::Sending;
        }
        let runner = self.runner(&project);
        self.git.running.push(Running {
            dir: project.clone(),
            text: t("creating a PR..."),
            runner: runner.clone(),
        });
        let open = self.github.source.open;
        let job = move || {
            let pushed = match seen.push {
                Some(_) => push(&runner, &pr, &seen).context("The push failed, so there is no PR"),
                None => Ok(()),
            };
            let sent = seen.push.is_some() && pushed.is_ok();
            let result = pushed.and_then(|()| {
                let result = open(&project, &pr);
                match sent {
                    true => result.context("The commits were pushed, but the PR was not created"),
                    false => result,
                }
            });
            (result, sent, project, pr)
        };
        self.work(job, |app, (result, sent, project, pr)| {
            app.git.running.retain(|r| r.dir != project);
            if sent {
                app.refresh_git();
            }
            app.pull_created(result, sent, project, pr);
        });
    }

    fn pull_created(&mut self, result: Result<String>, sent: bool, project: PathBuf, pr: NewPr) {
        match result {
            Ok(url) => {
                let text = say!("{} goes to {}.\n{}", pr.from, pr.to, url);
                if let Some(popup) = self.pull_popup(&project) {
                    popup.stage = Stage::Done(t(" PR created "), text);
                }
                if let Err(e) = self.store.set_target(&project, &pr.to) {
                    self.notice(&e);
                }
                self.load(&(project, Kind::Prs));
            }
            // Back to the form, so that the text is not lost.
            Err(e) => {
                if let Some(popup) = self.pull_popup(&project) {
                    popup.stage = Stage::Form;
                    if sent {
                        popup.branches.remote.push(pr.from);
                    }
                    self.compare_pull(project);
                }
                self.notice(&e);
            }
        }
    }
}
