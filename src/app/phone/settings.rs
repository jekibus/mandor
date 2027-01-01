//! The [PHONE] button: the bot, and the group of each project.

use std::path::{Path, PathBuf};
use std::thread;

use serde_json::json;

use super::super::{App, Popup};
use crate::editor::clipboard;
use crate::language::{self, say, t};
use crate::phone::api::{self, Api};
use crate::phone::popup::{Choice, PhonePopup, name};
use crate::phone::{Config, Group};

impl App {
    pub(in crate::app) fn open_phone(&mut self) {
        let typing = self.phone.config.token.is_empty();
        self.popups.push(Popup::Phone(PhonePopup::new(typing)));
    }

    pub(in crate::app) fn phone_config(&self) -> &Config {
        &self.phone.config
    }

    /// Projects of all leaders, and those that still have a group.
    pub(in crate::app) fn phone_projects(&self) -> Vec<PathBuf> {
        let leaders = self.store.leaders();
        let own = leaders.iter().flat_map(|l| self.store.projects(&l.name));
        let mut all: Vec<_> = own
            .chain(self.phone.config.groups.keys().cloned())
            .collect();
        all.sort_by_key(|p| name(p).to_lowercase());
        all.dedup();
        all
    }

    fn phone_popup(&mut self) -> Option<&mut PhonePopup> {
        self.popups.iter_mut().find_map(|p| match p {
            Popup::Phone(popup) => Some(popup),
            _ => None,
        })
    }

    pub(super) fn phone_note(&mut self, text: String) {
        if let Some(popup) = self.phone_popup() {
            popup.note = text;
        }
    }

    fn save_phone(&mut self) {
        if let Err(e) = self.phone.config.save(self.store.base()) {
            self.notice(&e);
        }
    }

    pub(in crate::app) fn phone_chosen(&mut self, choice: Option<Choice>) {
        let Some(choice) = choice else {
            return;
        };
        self.phone_note(String::new());
        match choice {
            Choice::Close => {
                self.phone.connecting = None;
                self.close_popup();
            }
            Choice::Back | Choice::Change => {
                self.phone.connecting = None;
                if let Some(popup) = self.phone_popup() {
                    popup.connecting = None;
                    popup.typing = choice == Choice::Change;
                    popup.token.clear();
                }
            }
            Choice::Save => self.save_token(),
            Choice::Connect(project) => {
                let code = super::key();
                self.phone.connecting = Some((project, code));
                self.phone.again = None;
                let connecting = self.phone.connecting.clone();
                if let Some(popup) = self.phone_popup() {
                    popup.connecting = connecting;
                }
            }
            Choice::Use(project, other) => {
                if let Some(group) = self.phone.config.groups.get(&other).cloned() {
                    self.add_group(project, group);
                }
            }
            Choice::Copy(text) => {
                thread::spawn(move || clipboard::copy(&text));
                self.phone_note(t("Copied.").into());
            }
            Choice::Test(project) => {
                let text = say!("Test: this group gets the news of {}.", name(&project));
                self.phone.say(&[project], &text);
                self.phone_note(t("Sent. Look at your phone.").into());
            }
            Choice::Buttons(project) => {
                if let Some(group) = self.phone.config.groups.get_mut(&project) {
                    group.buttons = !group.buttons;
                    group.commands = false;
                }
                self.save_phone();
            }
            Choice::Commands(project) => {
                if let Some(group) = self.phone.config.groups.get_mut(&project) {
                    group.commands = !group.commands;
                }
                self.save_phone();
            }
            Choice::Pause => self.phone.paused = !self.phone.paused,
            Choice::Off(project) => {
                self.phone.config.groups.remove(&project);
                self.save_phone();
            }
        }
    }

    fn save_token(&mut self) {
        let server = self.phone.server.clone();
        let Some(popup) = self.phone_popup() else {
            return;
        };
        let token = popup.token.trim().to_string();
        if let Err(e) = api::check(&token) {
            return popup.note = language::error(&e);
        }
        popup.busy = true;
        let api = Api { server, token };
        self.work(
            move || (api.call("getMe", &json!({})), api.token),
            |app, (result, token)| {
                let Some(popup) = app.phone_popup() else {
                    return;
                };
                popup.busy = false;
                let bot = match result {
                    Ok(me) => me["username"].as_str().unwrap_or_default().to_string(),
                    Err(e) => return popup.note = say!("Telegram says: {}", e.text),
                };
                (popup.typing, popup.note) = (false, String::new());
                popup.token.clear();
                // Another bot is not in the groups of the old one.
                if app.phone.config.bot != bot {
                    app.phone.config.groups.clear();
                }
                (app.phone.config.token, app.phone.config.bot) = (token, bot);
                (app.phone.offset, app.phone.again) = (None, None);
                app.phone.sent.clear();
                app.save_phone();
            },
        );
    }

    /// Somebody sent a code in a group. Only the one on this screen counts.
    pub(super) fn connect_group(
        &mut self,
        code: &str,
        chat: i64,
        title: String,
        from: Option<i64>,
    ) {
        let Some((project, _)) = self.phone.connecting.clone().filter(|(_, c)| c == code) else {
            return;
        };
        let Some(owner) = from else {
            return self.phone_note(
                t("You are an anonymous admin in that group. Turn that off there, and try again.")
                    .into(),
            );
        };
        let group = Group {
            chat,
            title,
            owner,
            buttons: false,
            commands: false,
        };
        self.add_group(project, group);
    }

    fn add_group(&mut self, project: PathBuf, group: Group) {
        self.phone.connecting = None;
        if let Some(popup) = self.phone_popup() {
            popup.connecting = None;
            popup.note = say!("Connected to {}.", group.title);
        }
        let group = Group {
            buttons: false,
            commands: false,
            ..group
        };
        let text = say!(
            "Connected: this group gets the news of {}.",
            name(Path::new(&project))
        );
        self.phone.note(&group, text);
        self.phone.config.groups.insert(project, group);
        self.save_phone();
    }

    pub(super) fn phone_moved(&mut self, from: i64, to: i64) {
        let groups = self.phone.config.groups.values_mut();
        let sent = self.phone.sent.iter_mut().map(|s| &mut s.group);
        for group in groups.chain(sent).filter(|g| g.chat == from) {
            group.chat = to;
        }
        self.save_phone();
    }
}
