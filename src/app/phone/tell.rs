//! What the phone is told, and how much of it.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use super::super::App;
use super::super::waiting::Waiting;
use super::{About, key};
use crate::inbox::batch::page;
use crate::language::Language;
use crate::phone::Group;
use crate::phone::quiz::Quiz;

/// One thing that waits, and the projects it belongs to.
struct Item {
    id: String,
    projects: Vec<PathBuf>,
    what: What,
}

enum What {
    Proposal(usize),
    /// The ID of its question, if it can be answered on the phone.
    Question(Option<String>),
    Plan(String),
    Finished,
}

impl App {
    /// Everything that waits now.
    fn phone_items(&self) -> Vec<Item> {
        let projects = |leader: &str, worker: &str| match self.store.worker_by_id(worker) {
            Some(w) => vec![w.project.clone()],
            None => self.store.projects(leader),
        };
        let mut items = Vec::new();
        for q in &self.phone.questions {
            items.push(Item {
                id: q.id.clone(),
                projects: projects(&q.leader, &q.worker),
                what: match q.input["plan"].is_string() {
                    true => What::Plan(q.id.clone()),
                    false => What::Question(Some(q.id.clone())),
                },
            });
        }
        for plan in self.phone.plans.iter().filter(|p| p.ready) {
            items.push(Item {
                id: plan.id.clone(),
                projects: self.store.projects(&plan.leader),
                what: What::Plan(plan.id.clone()),
            });
        }
        for waiting in self.waiting() {
            items.push(match waiting {
                Waiting::Session(i, _) => {
                    let s = &self.sessions[i];
                    let leader = s.leader.as_deref().unwrap_or_default();
                    let worker = s.worker.as_deref().unwrap_or_default();
                    let mut asked = self.phone.questions.iter();
                    if asked.any(|q| q.is_from(leader, worker)) {
                        continue;
                    }
                    Item {
                        id: format!("session {leader} {worker}"),
                        projects: projects(leader, worker),
                        what: What::Question(None),
                    }
                }
                Waiting::Proposal(i) => {
                    let p = &self.inbox[i];
                    Item {
                        id: page(p),
                        projects: self.projects_of(p),
                        what: What::Proposal(i),
                    }
                }
            });
        }
        items
    }

    pub(super) fn tell_phone(&mut self) {
        let mut items = self.phone_items();
        let now: HashSet<_> = items.iter().map(|i| i.id.clone()).collect();
        self.phone.told.retain(|id| now.contains(id));
        items.retain(|i| !self.phone.told.contains(&i.id));
        for projects in &self.phone.finished {
            items.push(Item {
                id: String::new(),
                projects: projects.clone(),
                what: What::Finished,
            });
        }
        items.retain(|i| !self.phone.groups(&i.projects).is_empty());
        if items.is_empty() || !self.away() {
            self.phone.since = None;
            return;
        }
        let since = *self.phone.since.get_or_insert_with(Instant::now);
        if since.elapsed() < self.phone.pace.gather {
            return;
        }
        self.phone.since = None;
        self.phone.finished.clear();
        let mut counts: Vec<(Group, Counts)> = Vec::new();
        for item in items {
            let groups = self.phone.groups(&item.projects);
            let main = groups.iter().find(|g| g.buttons).cloned();
            let main = main.filter(|group| self.send_item(&item, group));
            self.phone.told.insert(item.id);
            let main = main.map(|g| g.chat);
            for group in groups.into_iter().filter(|g| Some(g.chat) != main) {
                let i = counts.iter().position(|c| c.0.chat == group.chat);
                let i = i.unwrap_or_else(|| {
                    counts.push((group, Counts::default()));
                    counts.len() - 1
                });
                let count = &mut counts[i].1;
                match item.what {
                    What::Proposal(n) => count.kinds.push(self.inbox[n].title()),
                    What::Question(_) => count.questions += 1,
                    What::Plan(_) => count.plans += 1,
                    What::Finished => count.finished += 1,
                }
            }
        }
        for (group, count) in counts {
            let text = count.text(self.store.language(), group.buttons);
            self.phone.note(&group, text);
        }
    }

    /// With its own message and buttons. `false` if it can only be counted.
    fn send_item(&mut self, item: &Item, group: &Group) -> bool {
        let key = key();
        match &item.what {
            What::Proposal(i) => {
                let p = &self.inbox[*i];
                let (about, view) = (
                    About::Proposal(item.id.clone()),
                    self.phone_view(p, &key, group),
                );
                let who = p.owner().into();
                self.phone.send(key, group, who, about, view);
                true
            }
            What::Question(Some(id)) => {
                let question = self.phone.questions.iter().find(|q| &q.id == id);
                let Some((q, quiz)) = question.and_then(|q| Some((q, Quiz::new(&q.input)?))) else {
                    return false;
                };
                let worker = self.store.worker_by_id(&q.worker);
                let who =
                    worker.map_or_else(|| self.store.leader_title(&q.leader), |w| w.name.clone());
                let view = quiz.view(&key, &who, self.store.language());
                let about = About::Question(id.clone(), quiz);
                self.phone.send(key, group, who, about, view);
                true
            }
            What::Plan(id) => {
                let Some(view) = self.plan_view(id, &key) else {
                    return false;
                };
                let about = About::Plan(id.clone());
                self.phone.send(key, group, String::new(), about, view);
                true
            }
            _ => false,
        }
    }

    /// Minutes until the vault locks itself. Only said if something still waits.
    pub fn locks_soon(&mut self, minutes: u64) {
        let projects: Vec<_> = self
            .phone_items()
            .into_iter()
            .flat_map(|i| i.projects)
            .collect();
        let text = self.store.language().fill(
            "The vault locks in {} minutes, and something still waits for you.",
            &[&minutes.to_string()],
        );
        self.phone.say(&projects, &text);
    }

    /// Something that was approved did not work. The details are on the screen.
    pub(in crate::app) fn phone_problem(&mut self, project: PathBuf, title: &'static str) {
        if self.away() {
            let lang = self.store.language();
            let title = lang.say(title);
            let text = lang.fill("{} failed. Look at it on the computer.", &[title]);
            self.phone.say(&[project], &text);
        }
    }

    pub(in crate::app) fn phone_finished(&mut self, leader: &str) {
        // Its plan is sent instead.
        if !self.plan_ready(leader) && self.phone.connected() {
            self.phone.finished.push(self.store.projects(leader));
        }
    }
}

/// What a group only gets as numbers.
#[derive(Default)]
struct Counts {
    kinds: Vec<&'static str>,
    questions: usize,
    plans: usize,
    finished: usize,
}

impl Counts {
    /// `buttons`: they are on, but these cannot be decided on the phone.
    fn text(&self, lang: Language, buttons: bool) -> String {
        let mut lines = Vec::new();
        let mut add = |n: usize, one: &'static str, more: &'static str| match n {
            0 => {}
            1 => lines.push(one.to_string()),
            n => lines.push(lang.fill(more, &[&n.to_string()])),
        };
        let one = lang.say("1 approval waiting");
        add(self.kinds.len(), one, lang.say("{} approvals waiting"));
        let one = lang.say("1 question waiting");
        add(self.questions, one, lang.say("{} questions waiting"));
        let one = lang.say("1 plan waiting");
        add(self.plans, one, lang.say("{} plans waiting"));
        let one = lang.say("1 leader finished");
        add(self.finished, one, lang.say("{} leaders finished"));
        if !self.kinds.is_empty() {
            let mut each: Vec<_> = self.kinds.iter().map(|kind| lang.say(kind)).collect();
            each.sort_unstable();
            each.dedup();
            lines[0] += &format!(": {}", each.join(", "));
        }
        if self.kinds.len() + self.questions + self.plans > 0 {
            lines.push(String::new());
            lines.push(match buttons {
                true => lang.say("Decide it on the computer.").into(),
                false => lang
                    .say("Decide it on the computer, or turn on BUTTONS in [PHONE].")
                    .into(),
            });
        }
        lines.join("\n")
    }
}
