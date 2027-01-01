//! New leader popup: leader account, projects, worker accounts, and the most workers.

mod draw;
mod input;

use std::path::{Path, PathBuf};

use ratatui::layout::Rect;

use crate::folder::{self, Browser};
use crate::language::{Language, say, t};
use crate::store::{Choices, MAX_WORKERS, Project};
use crate::text::{leader_name, short_path};

/// Parts that can be clicked or selected by keyboard.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Item {
    Name,
    Account(usize),
    Project(usize),
    /// Project and account.
    Worker(usize, usize),
    Remove(usize),
    Add,
    Less,
    More,
    Cancel,
    Start,
    Terminal,
    Language,
}

pub enum Outcome {
    Stay,
    Close,
    /// A plain terminal, for example to log in to the first account.
    Terminal,
    /// The next language.
    Language,
    /// Leader name and its choices.
    Start(String, Choices),
}

pub struct Form {
    choices: Choices,
    /// The typed name. Empty means using the automatic name.
    typed: String,
    accounts: Vec<String>,
    home: PathBuf,
    items: Vec<(Item, Rect)>,
    focus: Item,
    first: usize,
    shown: usize,
    pub browser: Option<Browser>,
    /// Start screen: cannot be cancelled, because there is no session behind it.
    home_screen: bool,
    /// Area of the popup on screen.
    pub area: Rect,
    pub error: String,
    pub language: Language,
}

impl Form {
    pub fn new(
        mut choices: Choices,
        accounts: Vec<String>,
        home: &Path,
        home_screen: bool,
    ) -> Self {
        // An account that was removed from the laptop can no longer be chosen.
        if !accounts.contains(&choices.leader_account) {
            choices.leader_account = accounts.first().cloned().unwrap_or_default();
        }
        for p in &mut choices.projects {
            p.worker_accounts.retain(|a| accounts.contains(a));
        }
        let ready = choices.projects.iter().any(|p| p.enabled);
        let focus = match ready {
            _ if accounts.is_empty() => Item::Terminal,
            true => Item::Start,
            false => Item::Add,
        };
        Self {
            choices,
            typed: String::new(),
            accounts,
            home: home.to_path_buf(),
            items: Vec::new(),
            focus,
            first: 0,
            shown: 0,
            browser: None,
            home_screen,
            area: Rect::ZERO,
            error: String::new(),
            language: Language::default(),
        }
    }

    fn name(&self) -> String {
        if !self.typed.is_empty() {
            return self.typed.clone();
        }
        let enabled = self.choices.projects.iter().filter(|p| p.enabled);
        leader_name(enabled.map(|p| p.path.as_path()))
    }

    fn activate(&mut self, item: Item) -> Outcome {
        self.focus = item;
        self.error.clear();
        let c = &mut self.choices;
        match item {
            Item::Name => {}
            Item::Account(i) => c.leader_account = self.accounts[i].clone(),
            Item::Project(i) => c.projects[i].enabled = !c.projects[i].enabled,
            Item::Worker(i, a) => {
                let name = &self.accounts[a];
                let chosen = &mut c.projects[i].worker_accounts;
                match chosen.iter().position(|n| n == name) {
                    Some(at) => drop(chosen.remove(at)),
                    None => chosen.push(name.clone()),
                }
            }
            Item::Remove(i) => {
                c.projects.remove(i);
                self.focus = Item::Add;
            }
            Item::Add => {
                let last = c.projects.last().and_then(|p| p.path.parent());
                let dir = last.filter(|d| d.is_dir()).unwrap_or(&self.home);
                self.browser = Some(Browser::new(dir.to_path_buf(), &self.home));
            }
            Item::Less => c.max_workers = c.max_workers.saturating_sub(1).max(1),
            Item::More => c.max_workers = (c.max_workers + 1).min(MAX_WORKERS),
            Item::Cancel => return Outcome::Close,
            Item::Start => return self.start(),
            Item::Terminal => return Outcome::Terminal,
            Item::Language => return Outcome::Language,
        }
        Outcome::Stay
    }

    fn start(&mut self) -> Outcome {
        let projects = self.choices.projects.iter();
        let enabled: Vec<&Project> = projects.filter(|p| p.enabled).collect();
        let short = |p: &Project| short_path(&p.path, &self.home, 40);
        if self.accounts.is_empty() {
            self.error = t("No accounts yet. Log in to one in a terminal first.").into();
        } else if enabled.is_empty() {
            self.error = t("Check at least one project.").into();
        } else if let Some(p) = enabled.iter().find(|p| !p.path.is_dir()) {
            self.error = say!("Folder not found: {}", short(p));
        } else if let Some(p) = enabled.iter().find(|p| p.worker_accounts.is_empty()) {
            self.error = say!("Pick a worker account for {}", short(p));
        } else {
            return Outcome::Start(self.name(), self.choices.clone());
        }
        Outcome::Stay
    }

    fn add(&mut self, path: PathBuf) {
        match self.choices.projects.iter().position(|p| p.path == path) {
            Some(i) => self.choices.projects[i].enabled = true,
            None => self.choices.projects.push(Project {
                path,
                enabled: true,
                worker_accounts: vec![self.choices.leader_account.clone()],
            }),
        }
        self.first = self.choices.projects.len();
        self.focus = Item::Start;
    }

    fn browsed(&mut self, outcome: folder::Outcome) -> Outcome {
        match outcome {
            folder::Outcome::Stay => return Outcome::Stay,
            folder::Outcome::Cancel => {}
            folder::Outcome::Pick(path) => self.add(path),
        }
        self.browser = None;
        Outcome::Stay
    }
}
