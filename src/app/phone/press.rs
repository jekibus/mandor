//! What comes back from the phone: buttons, answers, and groups that connect.

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::super::{App, Popup};
use super::{About, Question};
use crate::inbox::batch::page;
use crate::ipc::Reply;
use crate::phone::api::Update;
use crate::phone::quiz::Next;
use crate::session::{Input, Session};

impl App {
    /// Listen only while something can come back.
    pub(super) fn poll_phone(&mut self) {
        let phone = &mut self.phone;
        let wanted = phone.connecting.is_some() || phone.config.groups.values().any(|g| g.buttons);
        if phone.polling || !wanted || phone.again.is_some_and(|at| Instant::now() < at) {
            return;
        }
        phone.polling = true;
        let (api, offset) = (phone.api(), phone.offset);
        let token = api.token.clone();
        self.work(
            move || api.updates(offset),
            move |app, result| {
                app.phone.polling = false;
                // An answer for a bot that was replaced meanwhile.
                if app.phone.config.token != token {
                    return;
                }
                match result {
                    Ok((updates, next)) => {
                        (app.phone.offset, app.phone.again) = (Some(next), None);
                        updates.into_iter().for_each(|u| app.phone_heard(u));
                    }
                    Err(e) => {
                        let wait = Duration::from_secs(e.wait.unwrap_or(10));
                        app.phone.again = Some(Instant::now() + wait);
                        app.phone_note(match e.text.starts_with("Conflict") {
                            true => {
                                "Another Mandor uses this bot. Make one bot per computer.".into()
                            }
                            false => e.text,
                        });
                    }
                }
            },
        );
    }

    fn phone_heard(&mut self, update: Update) {
        match update {
            Update::Start {
                code,
                chat,
                title,
                from,
            } => self.connect_group(&code, chat, title, from),
            Update::Moved(from, to) => self.phone_moved(from, to),
            Update::Reply {
                chat,
                message,
                from,
                text,
            } => {
                let mut sent = self.phone.sent.iter_mut().filter(|s| !s.over);
                let found = sent.find(|s| s.group.chat == chat && s.message == Some(message));
                let Some(s) = found.filter(|s| from == Some(s.group.owner)) else {
                    return;
                };
                let (key, group) = (s.key.clone(), s.group.clone());
                match &mut s.about {
                    About::Question(_, quiz) => {
                        quiz.typed(&text);
                        s.want = quiz.view(&s.key, &s.who, self.store.language());
                    }
                    About::Plan(id) => {
                        let id = id.clone();
                        match self.answer_plan(&id, Some(&text)) {
                            Ok(()) => self.close_sent(&key, "Sent to Claude."),
                            Err(why) => self.phone.note(&group, why.into()),
                        }
                    }
                    _ => return,
                }
                self.phone.touched = true;
            }
            Update::Press {
                id,
                chat,
                message,
                from,
                data,
            } => {
                let hint = self.pressed(chat, message, from, &data);
                let api = self.phone.api();
                let body =
                    json!({"callback_query_id": id, "text": hint, "show_alert": hint.len() > 20});
                self.work(move || api.call("answerCallbackQuery", &body), |_, _| {});
            }
        }
    }

    /// Returns a short answer for the user.
    fn pressed(&mut self, chat: i64, message: i64, from: i64, data: &str) -> &'static str {
        let lang = self.store.language();
        let gone = lang.say("This is not waiting any more.");
        let (key, what) = data.split_once(':').unwrap_or_default();
        let found = self
            .phone
            .sent
            .iter()
            .position(|s| s.key == key && s.group.chat == chat);
        let Some(i) = found else {
            // From before Mandor was started again.
            if self.phone.config.groups.values().any(|g| g.chat == chat) {
                let api = self.phone.api();
                let body = json!({"chat_id": chat, "message_id": message});
                self.work(move || api.call("editMessageReplyMarkup", &body), |_, _| {});
            }
            return gone;
        };
        let s = &mut self.phone.sent[i];
        if s.group.owner != from {
            return lang.say("Only the person who connected this group can decide.");
        }
        if s.over {
            return gone;
        }
        // An older version of the message, or something that was made up.
        if !s.want.buttons.iter().flatten().any(|b| b.1 == data) {
            return "";
        }
        self.phone.touched = true;
        match &mut s.about {
            About::Note => gone,
            About::Proposal(wanted) => {
                let wanted = wanted.clone();
                self.decide_from_phone(i, &wanted, what)
            }
            About::Plan(_) if what == "note" => {
                lang.say("Reply to this message with what to change.")
            }
            About::Plan(id) => {
                let id = id.clone();
                match self.answer_plan(&id, None) {
                    Ok(()) => {
                        self.phone.sent[i].close(lang.say("Started."));
                        ""
                    }
                    Err(why) => why,
                }
            }
            About::Question(id, quiz) => {
                let next = quiz.press(what);
                s.want = quiz.view(&s.key, &s.who, lang);
                match next {
                    Next::Stay => "",
                    Next::Hint(hint) => lang.say(hint),
                    Next::Send => {
                        let (id, answers) = (id.clone(), quiz.answers());
                        s.close(lang.say("Sent to Claude."));
                        self.answer_question(&id, answers);
                        ""
                    }
                }
            }
        }
    }

    fn decide_from_phone(&mut self, sent: usize, wanted: &str, what: &str) -> &'static str {
        let lang = self.store.language();
        let Some(i) = self.inbox.iter().position(|p| page(p) == wanted) else {
            return lang.say("This is not waiting any more.");
        };
        let p = &self.inbox[i];
        // Proposals of one worker build on each other.
        let id = &p.worker.session_id;
        let mut before = self.inbox[..i].iter();
        if !p.worker.name.is_empty() && before.any(|b| &b.worker.session_id == id) {
            return lang.say("Decide the earlier one of this worker first.");
        }
        let approve = match what {
            "yes" if self.fits_phone(p) => true,
            "no" => false,
            _ => return "",
        };
        // The Inbox shows the first proposal, and must not show another one under the same button.
        if i == 0 {
            self.popups.retain(|p| !matches!(p, Popup::Inbox(_)));
        }
        let proposal = self.inbox.remove(i);
        let done = match approve {
            true => lang.say("Approved."),
            false => lang.say("Rejected."),
        };
        self.phone.sent[sent].close(done);
        match approve {
            true => self.carry_out(proposal),
            false => self.reject(proposal),
        }
        done
    }

    /// The hook of Claude Code waits for `reply`. An empty answer leaves it to the screen.
    pub(in crate::app) fn asked(
        &mut self,
        leader: &str,
        worker: String,
        id: String,
        input: Value,
        reply: Sender<Reply>,
    ) {
        let projects = match self.store.worker_by_id(&worker) {
            Some(w) => vec![w.project.clone()],
            None => self.store.projects(leader),
        };
        if !self.phone.groups(&projects).iter().any(|g| g.buttons) {
            let text = String::new();
            let _ = reply.send(Reply { ok: true, text });
            return;
        }
        self.questions_over(leader, &worker);
        self.phone.questions.push(Question {
            id,
            leader: leader.into(),
            worker,
            input,
            reply,
            seen: false,
        });
    }

    fn answer_question(&mut self, id: &str, answers: Value) {
        if let Some(q) = self.phone.questions.iter().find(|q| q.id == id) {
            let mut input = q.input.clone();
            input["answers"] = answers;
            self.reply_to_hook(id, input.to_string());
        }
    }

    fn close_sent(&mut self, key: &str, why: &'static str) {
        let why = self.store.language().say(why);
        if let Some(s) = self.phone.sent.iter_mut().find(|s| s.key == key) {
            s.close(why);
        }
    }

    /// Claude goes on with this answer to its question.
    pub(super) fn reply_to_hook(&mut self, id: &str, text: String) {
        let Some(i) = self.phone.questions.iter().position(|q| q.id == id) else {
            return;
        };
        let q = self.phone.questions.remove(i);
        let _ = q.reply.send(Reply { ok: true, text });
        match q.worker.as_str() {
            "" => self.leader_heard(&q.leader, "Answered", ""),
            id => self.heard(id, "Answered", String::new()),
        }
    }

    /// The hook ended, for example because its session was closed.
    pub(in crate::app) fn answered_there(&mut self, id: &str) {
        self.phone.questions.retain(|q| q.id != id);
    }

    /// A session goes on, so its question was answered on the screen. Dropping it ends its hook.
    pub(in crate::app) fn questions_over(&mut self, leader: &str, worker: &str) {
        self.phone.questions.retain(|q| !q.is_from(leader, worker));
    }

    /// Also over once its dialog is gone, for example after Esc. Then Claude Code reports nothing.
    pub(super) fn see_questions(&mut self) {
        let sessions = &self.sessions;
        self.phone.questions.retain_mut(|q| {
            let own = |s: &&Session| {
                q.is_from(
                    s.leader.as_deref().unwrap_or_default(),
                    s.worker.as_deref().unwrap_or_default(),
                )
            };
            let Some(session) = sessions.iter().find(own) else {
                return false;
            };
            let dialog = session.screen().input() == Input::Hidden;
            q.seen |= dialog;
            dialog || !q.seen
        });
    }
}

impl Question {
    pub(super) fn is_from(&self, leader: &str, worker: &str) -> bool {
        match worker {
            "" => self.worker.is_empty() && self.leader == leader,
            id => self.worker == id,
        }
    }
}
