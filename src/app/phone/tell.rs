//! What the phone is told, and how much of it.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

use super::super::App;
use super::super::inbox::{Proposal, Step};
use super::super::waiting::Waiting;
use super::{About, key};
use crate::inbox::batch::page;
use crate::phone::popup::name;
use crate::phone::quiz::Quiz;
use crate::phone::{Group, View, clip, without_code};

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
    Finished,
}

impl Proposal {
    /// Only what stays on this computer and can be undone. The rest needs a look at the details.
    pub(super) fn fits_phone(&self) -> bool {
        match &self.step {
            Step::New(_) | Step::Continue | Step::Commit(_) => true,
            Step::Deliver(bundle) => bundle.push.is_none() && bundle.pr.is_none(),
            _ => false,
        }
    }

    fn phone_view(&self, key: &str) -> View {
        let project = name(&self.worker.project);
        let mut text = format!("{} · {}\n{project}\n", self.title(), self.owner());
        let mut buttons = vec![("REJECT".to_string(), format!("{key}:no"))];
        if self.fits_phone() {
            buttons.insert(0, ("APPROVE".into(), format!("{key}:yes")));
            if self.starts_worker() {
                let base = self.bases().map(|b| b.selected.as_str());
                let base = base.or(self.worker.base.as_deref()).unwrap_or("?");
                let (branch, account) = (self.worker.branch_label(), &self.worker.account);
                text += &format!("Branch {branch} from {base}, account {account}\n");
            }
            for line in self.note.lines().filter(|l| !l.trim().is_empty()) {
                text += &format!("{line}\n");
            }
            text += &format!("\n{}", without_code(&self.text));
        } else {
            text += &format!("{}\n\nApprove it on the computer.", clip(self.label(), 300));
        }
        View {
            text,
            buttons: vec![buttons],
        }
    }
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
                what: What::Question(Some(q.id.clone())),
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
                    let own = !p.worker.project.as_os_str().is_empty() && !p.about_leader();
                    Item {
                        id: page(p),
                        projects: match own {
                            true => vec![p.worker.project.clone()],
                            false => self.store.projects(&p.worker.leader),
                        },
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
        // By group: kinds of proposals, questions, and finished leaders that are only counted.
        let mut counts: Vec<(Group, Vec<&'static str>, usize, usize)> = Vec::new();
        for item in items {
            let groups: Vec<_> = self
                .phone
                .groups(&item.projects)
                .into_iter()
                .cloned()
                .collect();
            let main = groups.iter().find(|g| g.buttons).cloned();
            let main = main.filter(|group| self.send_item(&item, group));
            self.phone.told.insert(item.id);
            let main = main.map(|g| g.chat);
            for group in groups.into_iter().filter(|g| Some(g.chat) != main) {
                let i = counts.iter().position(|c| c.0.chat == group.chat);
                let i = i.unwrap_or_else(|| {
                    counts.push((group, Vec::new(), 0, 0));
                    counts.len() - 1
                });
                match item.what {
                    What::Proposal(n) => counts[i].1.push(self.inbox[n].title()),
                    What::Question(_) => counts[i].2 += 1,
                    What::Finished => counts[i].3 += 1,
                }
            }
        }
        for (group, kinds, questions, finished) in counts {
            let text = summary(&kinds, questions, finished);
            self.phone.note(&group, text);
        }
    }

    /// With its own message and buttons. `false` if it can only be counted.
    fn send_item(&mut self, item: &Item, group: &Group) -> bool {
        let key = key();
        match &item.what {
            What::Proposal(i) => {
                let p = &self.inbox[*i];
                let (about, view) = (About::Proposal(item.id.clone()), p.phone_view(&key));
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
                let who = worker.map_or(q.leader.clone(), |w| w.name.clone());
                let view = quiz.view(&key, &who);
                let about = About::Question(id.clone(), quiz);
                self.phone.send(key, group, who, about, view);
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
        let text =
            format!("The vault locks in {minutes} minutes, and something still waits for you.");
        self.phone.say(&projects, &text);
    }

    /// Something that was approved did not work. The details are on the screen.
    pub(in crate::app) fn phone_problem(&mut self, project: PathBuf, title: &str) {
        if self.away() {
            self.phone.say(
                &[project],
                &format!("{title} failed. Look at it on the computer."),
            );
        }
    }

    pub(in crate::app) fn phone_finished(&mut self, leader: &str) {
        if self.phone.connected() {
            self.phone.finished.push(self.store.projects(leader));
        }
    }
}

fn summary(kinds: &[&str], questions: usize, finished: usize) -> String {
    let count = |n: usize, what: &str| match n {
        1 => format!("1 {what}"),
        n => format!("{n} {what}s"),
    };
    let mut lines = Vec::new();
    if !kinds.is_empty() {
        let mut each = kinds.to_vec();
        each.sort_unstable();
        each.dedup();
        let (all, each) = (count(kinds.len(), "approval"), each.join(", "));
        lines.push(format!("{all} waiting: {each}"));
    }
    if questions > 0 {
        lines.push(format!("{} waiting", count(questions, "question")));
    }
    if finished > 0 {
        lines.push(format!("{} finished", count(finished, "leader")));
    }
    lines.join("\n")
}
