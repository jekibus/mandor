//! A leader's plan on the phone. The answer is what its own buttons on the screen would send.

use std::time::{Duration, Instant};

use serde_json::json;

use super::super::App;
use super::key;
use crate::phone::parts::{MOST, split, without_blocks};
use crate::phone::popup::name;
use crate::phone::{View, clip};
use crate::question::DENY;
use crate::session::Input;

/// For Claude Code to close the plan's panel, where text would become a comment.
const LEAVE: Duration = Duration::from_millis(1500);
/// Claude reports a message much sooner than this.
const ARRIVE: Duration = Duration::from_secs(20);

pub(super) struct Plan {
    pub id: String,
    pub leader: String,
    text: String,
    /// The leader finished answering, so it waits for the user.
    pub ready: bool,
}

/// A message on its way to a leader.
pub(super) struct Typing {
    leader: String,
    text: String,
    at: Instant,
    typed: bool,
}

impl App {
    /// The leader wrote or changed its plan. It may still ask something in the same turn.
    pub(in crate::app) fn phone_plan(&mut self, leader: &str, text: String) {
        self.phone.plans.retain(|p| p.leader != leader);
        self.phone.plans.push(Plan {
            id: key(),
            leader: leader.into(),
            text,
            ready: false,
        });
    }

    /// The leader finished answering. `true` if it waits for an answer about its plan.
    pub(super) fn plan_ready(&mut self, leader: &str) -> bool {
        let mut plans = self.phone.plans.iter_mut();
        match plans.find(|p| p.leader == leader) {
            Some(plan) if !plan.ready => {
                plan.ready = true;
                true
            }
            // It has gone on without changing the plan.
            _ => {
                self.phone.plans.retain(|p| p.leader != leader);
                false
            }
        }
    }

    /// The leader got a message, so nothing waits for an answer about its plan.
    pub(in crate::app) fn plan_answered(&mut self, leader: &str) {
        self.phone.plans.retain(|p| p.leader != leader);
        self.phone.typing.retain(|t| t.leader != leader);
    }

    /// `None` if it does not wait any more.
    pub(super) fn plan_view(&self, id: &str, key: &str) -> Option<View> {
        let lang = self.store.language();
        let asked = self.phone.questions.iter().find(|q| q.id == id);
        let (who, leader, plan) = match asked {
            Some(q) => {
                let worker = self.store.worker_by_id(&q.worker);
                let title = || self.store.leader_title(&q.leader);
                let who = worker.map_or_else(title, |w| w.name.clone());
                (who, &q.leader, q.input["plan"].as_str()?)
            }
            None => {
                let plan = self.phone.plans.iter().find(|p| p.id == id)?;
                (
                    self.store.leader_title(&plan.leader),
                    &plan.leader,
                    plan.text.as_str(),
                )
            }
        };
        let projects = self.store.projects(leader);
        let projects: Vec<_> = projects.iter().map(|p| name(p)).collect();
        let head = format!("{} · {who}\n{}", lang.say("PLAN"), projects.join(", "));
        let mut text = format!("{head}\n\n{}", without_blocks(plan).trim());
        let button = |label: &str, what: &str| (label.to_string(), format!("{key}:{what}"));
        let mut buttons = vec![button(lang.say("REVISE"), "note")];
        if split(&text).len() > MOST {
            text = format!("{}\n\n", clip(&text, 3000));
            text += lang.say("Too long for the phone.");
            text += " ";
            text += lang.say("Start it on the computer.");
        } else {
            buttons.insert(0, button(lang.say("START"), "yes"));
        }
        let buttons = vec![buttons];
        Some(View { text, buttons })
    }

    /// Without a note it starts. Returns why it cannot be sent.
    pub(super) fn answer_plan(&mut self, id: &str, note: Option<&str>) -> Result<(), &'static str> {
        let lang = self.store.language();
        if let Some(q) = self.phone.questions.iter().find(|q| q.id == id) {
            let answer = note.map_or(q.input.clone(), |note| json!({ DENY: note }));
            self.reply_to_hook(id, answer.to_string());
            return Ok(());
        }
        let Some(i) = self.phone.plans.iter().position(|p| p.id == id) else {
            return Err(lang.say("This is not waiting any more."));
        };
        let leader = self.phone.plans[i].leader.clone();
        let mut sessions = self.sessions.iter_mut();
        let session = sessions.find(|s| s.leader.as_deref() == Some(&leader) && s.alive());
        // Enter must not answer a dialog, or send text the user has not finished.
        let ready = |s: &&mut crate::session::Session| s.screen().input() == Input::Empty;
        let Some(session) = session.filter(ready) else {
            return Err(lang.say("The leader is not ready. Look at the computer."));
        };
        if session.screen().in_panel() {
            session.send(b"\x1b".to_vec());
        }
        self.phone.plans.remove(i);
        self.phone.typing.push(Typing {
            leader,
            text: match note {
                None => "Start the plan".into(),
                Some(note) => format!("On the plan: {note}"),
            },
            at: Instant::now(),
            typed: false,
        });
        Ok(())
    }

    /// Called on every draw.
    pub(super) fn type_plans(&mut self) {
        let mut lost = Vec::new();
        let sessions = &mut self.sessions;
        self.phone.typing.retain_mut(|t| {
            let mut own = sessions.iter_mut();
            let own = own.find(|s| s.leader.as_deref() == Some(&t.leader));
            if let Some(session) = own.filter(|_| !t.typed)
                && (t.at.elapsed() >= LEAVE || !session.screen().in_panel())
            {
                session.queue(&t.text);
                t.typed = true;
            }
            let wait = t.at.elapsed() < ARRIVE;
            if !wait {
                lost.push(t.leader.clone());
            }
            wait
        });
        let lang = self.store.language();
        for leader in lost {
            let text = lang.fill(
                "{} did not get your answer. Look at the computer.",
                &[&self.store.leader_title(&leader)],
            );
            self.phone.say(&self.store.projects(&leader), &text);
        }
    }
}
