//! The user's own git commands: right-click menus, buttons in the GIT tab, and results.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use ratatui::layout::Position;

use super::{App, Popup};
use crate::desk::Desk;
use crate::editor::{Editor, clipboard};
use crate::files::{Click, Mode, Place};
use crate::gitops::menu::{Item, Menu};
use crate::gitops::popup::{Answer, GitPopup, Kind};
use crate::gitops::{Done, Op, Ref, Runner, Running, plan};
use crate::language::{say, t};

/// How long the last command result is shown.
const NOTE: Duration = Duration::from_secs(6);
/// The most conflicting files listed by name.
const NAMES: usize = 8;

#[derive(Default)]
pub struct GitOps {
    pub(super) running: Vec<Running>,
    notes: HashMap<PathBuf, (String, Instant)>,
    /// Unfinished commit messages, so that they are not lost if the commit fails.
    messages: HashMap<PathBuf, String>,
}

impl GitOps {
    pub(super) fn note(&self, dir: &Path) -> Option<&str> {
        let note = self.notes.get(dir).filter(|(_, at)| at.elapsed() < NOTE);
        note.map(|(text, _)| text.as_str())
    }

    pub(super) fn busy(&self, dir: &Path) -> Option<&'static str> {
        let mut all = self.running.iter();
        all.find(|r| r.dir == dir).map(|r| r.text)
    }
}

impl App {
    /// Project folder of the open leader. Worker changes only go through the Inbox.
    pub(super) fn owns(&self, dir: &Path) -> bool {
        self.projects().iter().any(|p| p == dir)
    }

    pub(super) fn runner(&self, dir: &Path) -> Runner {
        let trash = self.store.base().join("trash");
        Runner::new(dir.into(), trash, self.checks.tracker.clone())
    }

    fn git_popup(&mut self, dir: PathBuf, kind: Kind) {
        self.popups
            .push(Popup::Git(Box::new(GitPopup::new(dir, kind))));
    }

    pub(super) fn commit_menu(&mut self, dir: PathBuf, id: &str, refs: &[Ref], at: Position) {
        let menu = Menu::commit(id, refs, self.owns(&dir), at);
        self.git_popup(dir, Kind::Menu(menu));
    }

    pub(super) fn change_menu(&mut self, dir: PathBuf, path: &str, at: Position) {
        if self.owns(&dir) {
            self.git_popup(dir, Kind::Menu(Menu::change(path, at)));
        }
    }

    pub(super) fn git_answered(&mut self, answer: Answer) {
        let Some(Popup::Git(popup)) = self.popups.last() else {
            return;
        };
        let (dir, message) = (popup.dir.clone(), popup.message());
        if matches!(answer, Answer::Stay) {
            return;
        }
        if let Some(message) = message {
            self.git.messages.insert(dir.clone(), message);
        }
        self.close_popup();
        match answer {
            Answer::Stay | Answer::Close => {}
            Answer::Run(op) => self.run_git(dir, op),
            Answer::Pick(item) => self.picked_item(dir, item),
        }
    }

    fn picked_item(&mut self, dir: PathBuf, item: Item) {
        let typed = String::new();
        match item {
            Item::Commit(id) => self.open_file(id, Mode::Commit),
            Item::Diff(path) => self.open_file(path, Mode::Diff),
            Item::File(path) => self.open_file(path, Mode::Full),
            Item::Copy(id) => match self.runner(&dir).git(&["rev-parse", &id]) {
                Ok(full) => {
                    clipboard::copy(full.trim());
                    self.git_note(dir, say!("Copied {}.", id));
                }
                Err(e) => self.notice(&e),
            },
            Item::Branch(id) => {
                let tag = false;
                self.git_popup(dir, Kind::Name { tag, id, typed });
            }
            Item::Tag(id) => {
                let tag = true;
                self.git_popup(dir, Kind::Name { tag, id, typed });
            }
            Item::Do(op) => self.ask_git(dir, op),
        }
    }

    fn git_note(&mut self, dir: PathBuf, text: String) {
        self.git.notes.insert(dir, (text, Instant::now()));
    }

    /// Ask first if needed, then run.
    fn ask_git(&mut self, dir: PathBuf, op: Op) {
        match plan(&self.runner(&dir), &op) {
            Ok(Some(plan)) => self.git_popup(dir, Kind::Confirm(plan, op)),
            Ok(None) => self.run_git(dir, op),
            Err(e) => self.notice(&e),
        }
    }

    fn run_git(&mut self, dir: PathBuf, op: Op) {
        // Checked again: the open session may have changed while the popup was shown.
        if !self.owns(&dir) {
            return;
        }
        if let Some(text) = self.git.busy(&dir) {
            return self.notice(&anyhow!("git is still {text}"));
        }
        let runner = self.runner(&dir);
        self.git.running.push(Running {
            dir: dir.clone(),
            text: op.doing(),
            runner: runner.clone(),
        });
        let job = move || (runner.run(&op), op);
        self.work(job, move |app, (result, op)| app.git_done(dir, &op, result));
    }

    /// Show the new state of files and commits soon.
    pub(super) fn refresh_git(&mut self) {
        self.refresh_folders();
        let desks = self.center.desks.values_mut();
        let histories = desks.flat_map(Desk::histories);
        histories.for_each(|h| h.timer.hurry());
    }

    fn git_done(&mut self, dir: PathBuf, op: &Op, result: Result<Done>) {
        self.git.running.retain(|r| r.dir != dir);
        self.refresh_git();
        match result {
            Ok(Done::Text(text)) => {
                if matches!(op, Op::Commit(..) | Op::Discard(_)) {
                    self.clear_picked(&dir);
                }
                if matches!(op, Op::Commit(..)) {
                    self.git.messages.remove(&dir);
                }
                self.git_note(dir, text);
            }
            Ok(Done::Conflict(files)) => {
                let mut text = String::from(t("These files have conflicts:\n"));
                for name in files.iter().take(NAMES) {
                    text += &format!("  {name}\n");
                }
                if files.len() > NAMES {
                    text += &say!("  and {} more\n", files.len() - NAMES);
                }
                text += t("Fix them, then COMMIT in the GIT tab,\nor ABORT there.");
                self.notice(&anyhow!(text));
            }
            Ok(Done::Next(next)) if self.owns(&dir) => self.ask_git(dir, next),
            Ok(Done::Next(_)) => {}
            Err(e) => self.notice(&e),
        }
    }

    /// Buttons in the GIT tab.
    pub(super) fn git_click(&mut self, place: Place, click: Click) {
        let dir = place.dir.clone();
        if !self.owns(&dir) {
            return;
        }
        if click == Click::Stop {
            let running = self.git.running.iter();
            return running
                .filter(|r| r.dir == dir)
                .for_each(|r| r.runner.stop());
        }
        let result = self.git_button(&place, click);
        if let Err(e) = result {
            self.notice(&e);
        }
    }

    fn git_button(&mut self, place: &Place, click: Click) -> Result<()> {
        let dir = place.dir.clone();
        let folder = self.files.folders.get(place);
        let folder = folder.context("still loading")?;
        let paths = folder.picked_paths();
        let status = folder.status.as_ref().context("still loading")?;
        let op = match click {
            Click::Fetch => Op::Fetch,
            Click::Pull => Op::Pull,
            Click::Push if status.branch.is_empty() => {
                return Err(anyhow!("no branch is open, so there is nothing to push"));
            }
            Click::Push => Op::Push(Ref::local(&status.branch)),
            Click::Abort(doing) => Op::Abort(doing),
            Click::Discard if paths.is_empty() => {
                return Err(anyhow!("check the files to discard first"));
            }
            Click::Discard => Op::Discard(paths),
            Click::Commit => {
                let merging = status.doing.is_some();
                if paths.is_empty() && !merging {
                    return Err(anyhow!("check the files to commit first"));
                }
                let old = self.git.messages.get(&dir);
                let text = Box::new(Editor::new(old.map_or("", String::as_str)));
                let kind = Kind::Commit {
                    paths,
                    text,
                    merging,
                };
                self.git_popup(dir, kind);
                return Ok(());
            }
            _ => return Ok(()),
        };
        self.ask_git(dir, op);
        Ok(())
    }
}
