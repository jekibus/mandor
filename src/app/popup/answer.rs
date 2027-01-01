//! Carries out the user's choice in a popup.

use anyhow::anyhow;

use super::Popup;
use crate::app::App;
use crate::form;
use crate::inbox::Choice;
use crate::language;
use crate::search::Search;

impl App {
    pub(super) fn chosen(&mut self, choice: Option<Choice>) {
        match choice {
            Some(Choice::Later) => self.close_popup(),
            Some(Choice::Base(name)) => self.pick_base(name),
            Some(Choice::Account(name)) => self.pick_account(name),
            Some(Choice::MoreBases) => self.popups.push(Popup::Search(Search::branches())),
            Some(choice) => self.decide(choice == Choice::Approve),
            None => {}
        }
    }

    pub(super) fn confirmed(&mut self) {
        match self.popups.last() {
            Some(Popup::DeleteWorker(asked, _)) => {
                let (worker, state) = (**asked).clone();
                self.close_popup();
                self.delete_worker(worker, state);
            }
            Some(Popup::DeleteRun(asked, _)) => {
                let (project, run) = (**asked).clone();
                self.close_popup();
                self.delete_run(&project, &run);
            }
            Some(Popup::Merge(_)) => self.confirm_merge(),
            Some(Popup::Quit(_)) => self.quit = true,
            Some(Popup::CloseTerm(id, _)) => {
                let id = *id;
                self.close_popup();
                self.close_terminal(id);
            }
            Some(Popup::CloseSession(key, _)) => {
                let key = key.clone();
                self.popups.pop();
                self.close_open_session(&key);
            }
            Some(Popup::Delete(name, _)) => {
                let name = name.clone();
                let result = self.store.delete_leader(&name);
                self.close_popup();
                match result {
                    Ok(left) => {
                        self.forget_drafts(&format!("leader {name}"));
                        if let Some(path) = left.first() {
                            let path = path.display();
                            self.notice(&anyhow!("{name} is deleted, but this is left: {path}"));
                        }
                    }
                    Err(e) => self.notice(&e),
                }
            }
            _ => {}
        }
    }

    pub(super) fn filled(&mut self, outcome: form::Outcome) {
        let result = match outcome {
            form::Outcome::Stay => return,
            form::Outcome::Close => return self.close_popup(),
            form::Outcome::Terminal => self.open_shell(),
            form::Outcome::Language => return self.next_language(),
            form::Outcome::Start(name, choices) => self.start_leader(&name, choices),
        };
        match (result, self.popups.last_mut()) {
            (Err(e), Some(Popup::Form(form))) => form.error = language::error(&e),
            _ => self.popups.clear(),
        }
    }

    /// The [D DETACH] button.
    pub(super) fn leave_terminal(&mut self) {
        if let Some(detach) = self.detach {
            self.close_popup();
            detach();
        }
    }
}
