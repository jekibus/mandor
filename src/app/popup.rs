//! Popups stacked on top of the screen, and how they are closed.

mod answer;

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};

use super::App;
use super::allowed::Allowed;
use super::manage::warning;
use super::merge::MergePopup;
use super::rename::Rename;
use crate::account::AccountPopup;
use crate::bar::Action;
use crate::cleanup::State;
use crate::details::Report;
use crate::editor::ask::Ask;
use crate::form::Form;
use crate::gitops::popup::GitPopup;
use crate::inbox::batch::Batch;
use crate::inbox::{InboxPopup, all};
use crate::language::{self, say, t};
use crate::limits;
use crate::manager::Manager;
use crate::phone::popup::PhonePopup;
use crate::pull::PullPopup;
use crate::remote::popup::RemotePopup;
use crate::run::Run;
use crate::search::{Kind, Search};
use crate::store::Worker;
use crate::text::clip;
use crate::view::{self, Buttons};

/// The most letters of a command in the question before it is removed.
const COMMAND: usize = 400;

pub enum Popup {
    Search(Search),
    Form(Box<Form>),
    Quit(Buttons),
    Inbox(InboxPopup),
    /// Everything that is waiting, with details.
    All(all::List),
    /// Several proposals to approve at once.
    Batch(Batch),
    Workers(Manager),
    /// The worker to delete, and its state when asked.
    DeleteWorker(Box<(Worker, State)>, Buttons),
    /// A command under RUN to remove, and its project.
    DeleteRun(Box<(PathBuf, Run)>, Buttons),
    Rename(Box<Rename>),
    /// Accounts for the workers of a leader.
    Allowed(Box<Allowed>),
    /// Name of the leader to delete.
    Delete(String, Buttons),
    /// A terminal that is still running something.
    CloseTerm(u64, Buttons),
    /// A session that is still open, by its key.
    CloseSession(String, Buttons),
    Merge(MergePopup),
    /// Move a session to another account.
    Account(Box<AccountPopup>),
    /// A new PR.
    Pull(Box<PullPopup>),
    /// A file that is not saved yet.
    Ask(Box<Ask>),
    /// Menus and confirmations for git commands.
    Git(Box<GitPopup>),
    /// Details of account limits.
    Limits(limits::Hits),
    /// The last report of a session.
    Report(Report),
    /// Mandor on another computer.
    Remote(RemotePopup),
    /// Telegram groups for the phone.
    Phone(PhonePopup),
    /// An error message.
    Notice(String, Buttons),
}

impl App {
    /// Close the top popup. With no session open, the start screen holds the new leader form.
    pub fn close_popup(&mut self) {
        self.popups.pop();
        self.show_home();
    }

    pub(super) fn show_home(&mut self) {
        if self.popups.is_empty() && self.sessions.is_empty() {
            self.open_form();
        }
    }

    pub(super) fn open_form(&mut self) {
        let is_form = |p: &Popup| matches!(p, Popup::Form(_));
        if !self.popups.last().is_some_and(is_form) {
            let choices = self.store.choices().clone();
            let home = self.sessions.is_empty();
            let form = Form::new(choices, self.store.accounts(), self.store.home(), home);
            self.popups.push(Popup::Form(Box::new(form)));
        }
    }

    pub(super) fn notice(&mut self, error: &anyhow::Error) {
        let text = language::error(error);
        self.popups.push(Popup::Notice(text, Buttons::default()));
    }

    pub(super) fn draw_popups(&mut self, f: &mut Frame) {
        let alive = self.sessions.iter().filter(|s| s.alive()).count();
        let terminals = self.count_terminals();
        let workers = self.alive_workers();
        if let Some(Popup::Search(Search { kind, .. })) = self.popups.last()
            && matches!(kind, Kind::Open | Kind::File)
        {
            self.load_files();
        }
        self.debounce();
        self.search_texts();
        let entries = self.found(self.seeks());
        let middle = self.areas.center;
        let detach = self.detach.is_some();
        let busy = !self.git.running.is_empty();
        let (accounts, costs) = (self.accounts(), self.costs());
        let waiting = self.waiting_entries();
        let several = self.batch().len() > 1;
        let alone = !several && self.inbox.len() > 1;
        let unsaved = match self.popups.last() {
            Some(Popup::Delete(name, _)) => self.count_unsaved(&format!("leader {name}")),
            Some(Popup::DeleteWorker(asked, _)) => {
                self.count_unsaved(&format!("worker {}", asked.0.session_id))
            }
            Some(Popup::Quit(_)) => self.all_unsaved(),
            _ => 0,
        };
        let closing = match self.popups.last() {
            Some(Popup::CloseSession(key, _)) => self.close_question(key),
            _ => Default::default(),
        };
        let phone = match self.popups.iter().any(|p| matches!(p, Popup::Phone(_))) {
            true => (self.phone_config().clone(), self.phone_projects()),
            false => Default::default(),
        };
        let (paused, language) = (self.phone.paused, self.store.language());
        for popup in &mut self.popups {
            match popup {
                Popup::CloseSession(_, buttons) => {
                    *buttons = view::confirm(f, &closing.0, &closing.1, t("[Y CLOSE]"));
                }
                Popup::All(list) => list.draw(f, &waiting, several, alone),
                Popup::Batch(batch) => batch.draw(f),
                Popup::Report(report) => report.draw(f),
                Popup::Search(search) => search.draw(f, &entries),
                Popup::Form(form) => {
                    form.language = language;
                    form.draw(f, middle, &self.limits);
                }
                Popup::Inbox(popup) => {
                    if let Some(p) = self.inbox.first() {
                        popup.draw(f, p, &accounts, self.inbox.len());
                    }
                }
                Popup::Workers(manager) => manager.draw(f, &workers),
                Popup::DeleteWorker(asked, buttons) => {
                    let (worker, state) = &**asked;
                    let alive = workers.contains(&worker.session_id);
                    let runs = self.store.runs_for(&worker.session_id);
                    let text = warning(state, alive, unsaved, &runs);
                    let title = say!(" Delete worker {}? ", worker.name);
                    *buttons = view::confirm(f, &title, &text, t("[Y DEL]"));
                }
                Popup::DeleteRun(asked, buttons) => {
                    let run = &asked.1;
                    let text = say!(
                        "{}\n\nOnly the command is removed, no files.",
                        clip(&run.command, COMMAND)
                    );
                    let title = say!(" Remove command {}? ", run.name);
                    *buttons = view::confirm(f, &title, &text, t("[Y DEL]"));
                }
                Popup::Quit(buttons) => {
                    let mut text = say!("Running sessions: {}.", alive);
                    if terminals > 0 {
                        text += &say!("\nOpen terminals: {}.", terminals);
                    }
                    if busy {
                        text += t("\nA git command is still running.");
                    }
                    if unsaved > 0 {
                        text += &say!("\nUnsaved files: {}, kept for next time.", unsaved);
                    }
                    text += match crate::vault::inside() {
                        true => t("\nQUIT stops everything and locks the vault."),
                        false => t("\nQUIT stops everything."),
                    };
                    let mut other = "";
                    if detach {
                        text += t("\nDETACH keeps it working. Type mandor to come back.");
                        other = t("[D DETACH]");
                    }
                    *buttons = view::choose(f, t(" Quit Mandor? "), &text, t("[Y QUIT]"), other);
                }
                Popup::Delete(name, buttons) => {
                    let mut text = String::from(t(
                        "Its Claude conversations are deleted too.\nThis cannot be undone.",
                    ));
                    if unsaved > 0 {
                        text += &say!("\nUnsaved files that will be LOST: {}.", unsaved);
                    }
                    *buttons = view::confirm(
                        f,
                        &say!(" Delete {}? ", self.store.leader_title(name)),
                        &text,
                        t("[Y DEL]"),
                    );
                }
                Popup::CloseTerm(_, buttons) => {
                    let text = t("A program is still running in it and will be stopped.");
                    *buttons = view::confirm(f, t(" Close this terminal? "), text, t("[Y CLOSE]"));
                }
                Popup::Rename(rename) => rename.draw(f),
                Popup::Allowed(popup) => popup.draw(f),
                Popup::Remote(popup) => popup.draw(f),
                Popup::Phone(popup) => popup.draw(f, &phone.0, &phone.1, paused),
                Popup::Merge(popup) => popup.draw(f),
                Popup::Pull(popup) => popup.draw(f),
                Popup::Account(popup) => popup.draw(f),
                Popup::Ask(ask) => ask.draw(f),
                Popup::Git(popup) => popup.draw(f),
                Popup::Limits(buttons) => {
                    *buttons = limits::popup(f, &self.limits, &costs, language)
                }
                Popup::Notice(text, buttons) => {
                    *buttons = view::confirm(f, t(" Failed "), text, "")
                }
            }
        }
    }

    pub(super) fn popup_key(&mut self, k: &KeyEvent, action: Option<Action>) {
        // Enter picks from what was typed, not from the list before the delay.
        if let (Some(Popup::Search(search)), KeyCode::Enter) = (self.popups.last_mut(), k.code) {
            search.apply();
        }
        let entries = self.found(self.seeks());
        match (self.popups.last_mut(), action) {
            (Some(Popup::Form(_)), Some(action)) => self.run(action),
            (Some(Popup::Search(_)), Some(Action::Quit)) => self.run(Action::Quit),
            (Some(Popup::Search(search)), _) => {
                let outcome = search.on_key(k, &entries);
                self.searched(outcome);
            }
            (Some(Popup::Form(form)), None) => {
                let outcome = form.on_key(k);
                self.filled(outcome);
            }
            (Some(Popup::Inbox(popup)), _) => {
                let choice = popup.on_key(k);
                self.chosen(choice);
            }
            (Some(Popup::Ask(ask)), _) => {
                let choice = ask.on_key(k);
                self.answered(choice);
            }
            (Some(Popup::Allowed(popup)), _) => {
                let choice = popup.on_key(k);
                self.allowed_answered(choice);
            }
            (Some(Popup::Rename(rename)), _) => {
                let choice = rename.on_key(k);
                self.renamed(choice);
            }
            (Some(Popup::Git(popup)), _) => {
                let answer = popup.on_key(k);
                self.git_answered(answer);
            }
            (Some(Popup::Account(popup)), _) => {
                let answer = popup.on_key(k);
                self.account_answered(answer);
            }
            (Some(Popup::Pull(popup)), _) => {
                let answer = popup.on_key(k);
                self.pull_answered(answer);
            }
            (Some(Popup::Report(report)), _) => {
                if report.on_key(k) {
                    self.close_popup();
                }
            }
            (Some(Popup::All(list)), _) => {
                let outcome = list.on_key(k);
                self.listed(outcome);
            }
            (Some(Popup::Batch(batch)), _) => {
                let answer = batch.on_key(k);
                self.batch_answered(answer);
            }
            (Some(Popup::Workers(manager)), _) => {
                let outcome = manager.on_key(k);
                self.managed(outcome);
            }
            (Some(Popup::Limits(hits)), _) if matches!(k.code, KeyCode::Char('1'..='9')) => {
                if let Some(session) = hits.switch_key(k.code) {
                    self.ask_account(session);
                }
            }
            (Some(Popup::Remote(popup)), _) => {
                let choice = popup.on_key(k);
                self.remote_chosen(choice);
            }
            (Some(Popup::Phone(popup)), _) => {
                let choice = popup.on_key(k);
                self.phone_chosen(choice);
            }
            (Some(Popup::Quit(_)), _) if k.code == KeyCode::Enter => self.quit = true,
            (Some(Popup::Quit(_)), _) if matches!(k.code, KeyCode::Char('d' | 'D')) => {
                self.leave_terminal();
            }
            _ => match k.code {
                KeyCode::Char('y' | 'Y') => self.confirmed(),
                KeyCode::Char('n' | 'N') | KeyCode::Esc => self.close_popup(),
                _ => {}
            },
        }
    }

    /// Returns `false` if the click was not for the popup, for example in the left column.
    pub(super) fn popup_mouse(&mut self, m: &MouseEvent) -> bool {
        let pos = Position::new(m.column, m.row);
        let down = matches!(m.kind, MouseEventKind::Down(_));
        let entries = self.found(self.seeks());
        match self.popups.last_mut() {
            None => return false,
            Some(Popup::Form(form)) => {
                if !form.area.contains(pos) {
                    return false;
                }
                let outcome = form.on_mouse(m);
                self.filled(outcome);
            }
            Some(Popup::Search(search)) => {
                let outcome = search.on_mouse(m, &entries);
                self.searched(outcome);
            }
            Some(Popup::Inbox(popup)) => {
                let choice = popup.on_mouse(m);
                self.chosen(choice);
            }
            Some(Popup::Report(report)) => {
                if report.on_mouse(m) {
                    self.close_popup();
                }
            }
            Some(Popup::All(list)) => {
                let outcome = list.on_mouse(m);
                self.listed(outcome);
            }
            Some(Popup::Batch(batch)) => {
                let answer = batch.on_mouse(m);
                self.batch_answered(answer);
            }
            Some(Popup::Workers(manager)) => {
                let outcome = manager.on_mouse(m);
                self.managed(outcome);
            }
            Some(Popup::Limits(hits)) if down => {
                if let Some(session) = hits.switch_at(pos) {
                    self.ask_account(session);
                } else if hits.language.contains(pos) {
                    self.next_language();
                } else if hits.close.contains(pos) {
                    self.close_popup();
                }
            }
            Some(Popup::Limits(_)) => {}
            Some(Popup::Git(popup)) => {
                let answer = popup.on_mouse(m);
                self.git_answered(answer);
            }
            Some(Popup::Account(popup)) => {
                let answer = popup.on_mouse(m);
                self.account_answered(answer);
            }
            Some(Popup::Pull(popup)) => {
                let answer = popup.on_mouse(m);
                self.pull_answered(answer);
            }
            Some(Popup::Remote(popup)) => {
                let choice = popup.on_mouse(m);
                self.remote_chosen(choice);
            }
            Some(Popup::Phone(popup)) => {
                let choice = popup.on_mouse(m);
                self.phone_chosen(choice);
            }
            Some(Popup::Allowed(popup)) => {
                let choice = popup.on_mouse(m);
                self.allowed_answered(choice);
            }
            Some(Popup::Rename(rename)) => {
                let choice = rename.click(pos).filter(|_| down);
                self.renamed(choice);
            }
            Some(Popup::Ask(ask)) => {
                let choice = ask.click(pos).filter(|_| down);
                self.answered(choice);
            }
            Some(
                Popup::Quit(b)
                | Popup::DeleteWorker(_, b)
                | Popup::Delete(_, b)
                | Popup::DeleteRun(_, b)
                | Popup::CloseTerm(_, b)
                | Popup::CloseSession(_, b)
                | Popup::Notice(_, b)
                | Popup::Merge(MergePopup { buttons: b, .. }),
            ) => {
                if down && b.yes.contains(pos) {
                    self.confirmed();
                } else if down && b.other.contains(pos) {
                    self.leave_terminal();
                } else if down && b.no.contains(pos) {
                    self.close_popup();
                }
            }
        }
        true
    }
}

/// Keys that still work while a popup is open are handled in `popup_key`;
/// the button bar follows the same rules through this function.
pub fn bar_works(popup: Option<&Popup>, action: Action) -> bool {
    match popup {
        None | Some(Popup::Form(_)) => true,
        Some(Popup::Search(_)) => action == Action::Quit,
        Some(_) => false,
    }
}

pub fn covers(popup: Option<&Popup>) -> Rect {
    match popup {
        Some(Popup::Form(form)) => form.area,
        _ => Rect::ZERO,
    }
}
