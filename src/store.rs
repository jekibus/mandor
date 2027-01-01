//! Mandor's settings in `~/.mandor`: projects, accounts, and the list of leaders.

mod launch;
mod leaders;
mod workers;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Deserializer, Serialize};

use crate::claude;
use crate::language::Language;
use crate::notify::News;
use crate::run::Run;
use crate::worker::Link;

pub use self::workers::{Issues, Pr, Task, Worker};

pub const MAX_WORKERS: u8 = 8;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub path: PathBuf,
    pub enabled: bool,
    /// Accounts workers may use. Old settings only held one account.
    #[serde(alias = "worker_account", deserialize_with = "one_or_many")]
    pub worker_accounts: Vec<String>,
}

/// Leaders that were created, kept so that their conversation can be resumed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Leader {
    /// Also the name of its folder, so it never changes.
    pub name: String,
    /// The name the user gave it later.
    #[serde(default)]
    pub title: Option<String>,
    pub account: String,
    pub session_id: String,
    pub projects: Vec<Project>,
    pub max_workers: u8,
    /// Accounts used before. Their project memory may still be read.
    #[serde(default)]
    pub past_accounts: Vec<String>,
    /// Last opened, in seconds since 1970.
    #[serde(default)]
    pub opened_at: u64,
}

impl Leader {
    /// The name the user sees.
    pub fn title(&self) -> &str {
        self.title.as_ref().unwrap_or(&self.name)
    }
}

/// Choices in the new leader popup.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choices {
    pub leader_account: String,
    pub projects: Vec<Project>,
    pub max_workers: u8,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            leader_account: String::new(),
            projects: Vec::new(),
            max_workers: 5,
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Config {
    choices: Choices,
    leaders: Vec<Leader>,
    workers: Vec<Worker>,
    /// Last base branch for each project.
    bases: HashMap<PathBuf, String>,
    /// Target of the last PR the user made for each project.
    targets: HashMap<PathBuf, String>,
    /// Check command before a commit for each project.
    checks: HashMap<PathBuf, String>,
    /// Commands that leaders may run in each project.
    runs: HashMap<PathBuf, Vec<Run>>,
    /// Status picked for the issue list of each project. Empty: issues without one.
    statuses: HashMap<PathBuf, String>,
    /// Issues that were sent to a leader to plan, and that leader, for each project.
    planned: HashMap<PathBuf, BTreeMap<u64, String>>,
    /// Laptop notifications are turned off.
    muted: bool,
    news: Option<News>,
    /// The Mac may sleep while Claude works.
    sleepy: bool,
    language: Language,
}

pub struct Store {
    base: PathBuf,
    home: PathBuf,
    config: Config,
    /// Absent in UI tests.
    pub link: Option<Link>,
}

impl Store {
    pub fn load(home: &Path, base: &Path) -> Result<Self> {
        let file = base.join("config.json");
        let config = match fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .with_context(|| format!("{} is damaged", file.display()))?,
            Err(e) if e.kind() == ErrorKind::NotFound => Config::default(),
            Err(e) => return Err(e).with_context(|| format!("cannot read {}", file.display())),
        };
        Ok(Self {
            base: base.to_path_buf(),
            home: home.to_path_buf(),
            config,
            link: None,
        })
    }

    pub fn base(&self) -> &Path {
        &self.base
    }

    pub fn home(&self) -> &Path {
        &self.home
    }

    pub fn choices(&self) -> &Choices {
        &self.config.choices
    }

    /// Keep the Mac awake while Claude works.
    pub fn awake(&self) -> bool {
        !self.config.sleepy
    }

    pub fn set_awake(&mut self, awake: bool) -> Result<()> {
        self.config.sleepy = !awake;
        self.save()
    }

    pub fn news(&self) -> Option<&News> {
        self.config.news.as_ref()
    }

    pub fn set_news(&mut self, news: News) -> Result<()> {
        self.config.news = Some(news);
        self.save()
    }

    pub fn muted(&self) -> bool {
        self.config.muted
    }

    pub fn set_muted(&mut self, muted: bool) -> Result<()> {
        self.config.muted = muted;
        self.save()
    }

    pub fn language(&self) -> Language {
        self.config.language
    }

    pub fn set_language(&mut self, language: Language) -> Result<()> {
        self.config.language = language;
        crate::language::set(language);
        self.save()
    }

    pub fn check(&self, project: &Path) -> Option<&String> {
        self.config.checks.get(project)
    }

    pub fn set_check(&mut self, project: &Path, command: Option<String>) -> Result<()> {
        match command {
            Some(command) => self.config.checks.insert(project.into(), command),
            None => self.config.checks.remove(project),
        };
        self.save()
    }

    pub fn runs(&self, project: &Path) -> &[Run] {
        self.config.runs.get(project).map_or(&[], Vec::as_slice)
    }

    /// Add it, or replace the one with the same name.
    pub fn set_run(&mut self, project: &Path, run: Run) -> Result<()> {
        let all = self.config.runs.entry(project.into()).or_default();
        match all.iter_mut().find(|r| r.name == run.name) {
            Some(old) => *old = run,
            None => all.push(run),
        }
        self.save()
    }

    pub fn remove_run(&mut self, project: &Path, name: &str) -> Result<()> {
        if let Some(all) = self.config.runs.get_mut(project) {
            all.retain(|r| r.name != name);
        }
        self.save()
    }

    /// Commands that are only for this worker, with their project.
    pub fn runs_for(&self, worker: &str) -> Vec<(PathBuf, String)> {
        let all = self.config.runs.iter();
        let all = all.flat_map(|(path, runs)| runs.iter().map(move |r| (path, r)));
        let own = all.filter(|(_, r)| r.worker.as_deref() == Some(worker));
        own.map(|(path, r)| (path.clone(), r.name.clone()))
            .collect()
    }

    pub fn status(&self, project: &Path) -> Option<&String> {
        self.config.statuses.get(project)
    }

    pub fn set_status(&mut self, project: &Path, status: Option<String>) -> Result<()> {
        match status {
            Some(status) => self.config.statuses.insert(project.into(), status),
            None => self.config.statuses.remove(project),
        };
        self.save()
    }

    pub fn accounts(&self) -> Vec<String> {
        claude::accounts(&self.home)
    }

    /// Write to a temporary file first, so that the settings do not break if interrupted.
    fn save(&self) -> Result<()> {
        fs::create_dir_all(&self.base)?;
        let file = self.base.join("config.json");
        let temp = self.base.join("config.json.tmp");
        fs::write(&temp, serde_json::to_vec_pretty(&self.config)?)?;
        fs::rename(&temp, &file).with_context(|| format!("cannot save {}", file.display()))
    }
}

fn one_or_many<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Accounts {
        One(String),
        Many(Vec<String>),
    }
    Ok(match Accounts::deserialize(d)? {
        Accounts::One(name) => vec![name],
        Accounts::Many(names) => names,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_old_single_account() {
        let old = r#"{"path":"/x","enabled":true,"worker_account":"job"}"#;
        let project: Project = serde_json::from_str(old).unwrap();
        assert_eq!(project.worker_accounts, ["job"]);
        let new = serde_json::to_string(&project).unwrap();
        assert_eq!(serde_json::from_str::<Project>(&new).unwrap(), project);
    }

    #[test]
    fn refuses_broken_config() {
        let dir = crate::tests::temp_dir();
        fs::write(dir.join("config.json"), "{broken").unwrap();
        assert!(Store::load(&dir, &dir).is_err());
        assert_eq!(
            fs::read_to_string(dir.join("config.json")).unwrap(),
            "{broken"
        );
    }
}
