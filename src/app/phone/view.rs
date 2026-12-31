//! How a proposal looks on the phone, and whether it can be approved there.

use std::path::PathBuf;

use super::super::inbox::Step;
use super::super::{App, Proposal};
use crate::language::Language;
use crate::phone::parts::{MOST, split};
use crate::phone::popup::name;
use crate::phone::{Group, View, clip, without_code};

/// Letters of a task that is too long for the phone.
const START: usize = 3000;

impl App {
    /// The projects whose groups hear about it.
    pub(super) fn projects_of(&self, p: &Proposal) -> Vec<PathBuf> {
        match p.worker.project.as_os_str().is_empty() || p.about_leader() {
            true => self.store.projects(&p.worker.leader),
            false => vec![p.worker.project.clone()],
        }
    }

    /// Only what can be read well on a phone, and is easy to undo.
    pub(super) fn fits_phone(&self, p: &Proposal) -> bool {
        match &p.step {
            Step::New(_) | Step::Continue | Step::Commit(_) => true,
            Step::Deliver(bundle) => bundle.push.is_none() && bundle.pr.is_none(),
            Step::SetRun(run) => {
                let group = self.phone.groups(&self.projects_of(p)).pop();
                let mut runs = self.store.runs(&p.worker.project).iter();
                // It would no longer ask before every start, for example of a deployment.
                let frees = runs.any(|old| old.name == run.name && old.ask && !run.ask);
                group.is_some_and(|g| g.commands) && !frees
            }
            _ => false,
        }
    }

    pub(super) fn phone_view(&self, p: &Proposal, key: &str, group: &Group) -> View {
        let lang = self.store.language();
        let project = name(&p.worker.project);
        let mut text = format!("{} · {}\n{project}\n", lang.say(p.title()), p.label());
        let mut fits = self.fits_phone(p);
        if let Step::SetRun(run) | Step::StartRun(run) = &p.step {
            text += &format!("\n{}\n\n    {}\n\n", lang.say("Runs:"), run.command);
            text += lang.say("It runs outside the sandbox, with all your rights.");
            text += "\n";
            text += match (&p.step, run.ask) {
                (Step::StartRun(_), _) => lang.say("It starts right after you approve it."),
                (_, true) => lang.say("Every start by a leader needs your approval."),
                _ => lang.say("Leaders may then start it again without asking."),
            };
        } else if fits {
            text += &details(p, lang);
        }
        if fits && split(&text).len() > MOST {
            fits = false;
            text = format!("{}\n", clip(&text, START));
            text += lang.say("Too long for the phone.");
        }
        let mut buttons = vec![(lang.say("REJECT").to_string(), format!("{key}:no"))];
        if fits {
            buttons.insert(0, (lang.say("APPROVE").into(), format!("{key}:yes")));
        } else {
            text += &format!("\n\n{}", lang.say("Approve it on the computer."));
            if matches!(p.step, Step::SetRun(_)) && !group.commands {
                text += " ";
                text += lang.say("To do it here, turn on COMMANDS in [PHONE].");
            }
        }
        View {
            text,
            buttons: vec![buttons],
        }
    }
}

fn details(p: &Proposal, lang: Language) -> String {
    let mut text = String::new();
    if p.starts_worker() {
        let base = p.bases().map(|b| b.selected.as_str());
        let base = base.or(p.worker.base.as_deref()).unwrap_or("?");
        let values = [&p.worker.branch_label(), base, &p.worker.account];
        text += &lang.fill("Branch {} from {}, account {}", &values);
        text += "\n";
    }
    for line in p.note.lines().filter(|l| !l.trim().is_empty()) {
        text += &format!("{line}\n");
    }
    text + "\n" + &without_code(&p.text)
}
