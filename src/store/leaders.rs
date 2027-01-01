//! Creating, resuming, and deleting leaders.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};

use super::{Choices, Leader, Project, Store, Worker};
use crate::claude;
use crate::session::Spec;
use crate::text::{folder_name, now};

/// The longest name the user can give.
const TITLE: usize = 40;

impl Store {
    pub fn leader_account(&self, name: &str) -> Option<String> {
        let mut all = self.config.leaders.iter();
        all.find(|l| l.name == name).map(|l| l.account.clone())
    }

    /// The name the user sees for this leader.
    pub fn leader_title(&self, name: &str) -> String {
        let found = self.config.leaders.iter().find(|l| l.name == name);
        found.map_or(name, Leader::title).to_string()
    }

    /// Only for the user. Its folder keeps the old name, because Claude finds a conversation by its
    /// folder. An empty title brings back the first name.
    pub fn rename_leader(&mut self, name: &str, title: &str) -> Result<()> {
        let title = title.trim();
        if title.chars().count() > TITLE {
            bail!("at most {TITLE} letters");
        }
        let mut others = self.config.leaders.iter().filter(|l| l.name != name);
        if others.any(|l| l.title() == title || l.name == title) {
            bail!("another leader has this name");
        }
        let found = self.config.leaders.iter_mut().find(|l| l.name == name);
        let leader = found.context("unknown leader")?;
        leader.title = (!title.is_empty() && title != name).then(|| title.to_string());
        self.save()
    }

    /// Save the new account for a worker, or for its leader if the worker name is empty.
    pub fn set_account(&mut self, w: &Worker) -> Result<()> {
        if w.name.is_empty() {
            let mut all = self.config.leaders.iter_mut();
            let found = all.find(|l| l.name == w.leader);
            let leader = found.context("unknown leader")?;
            let old = std::mem::replace(&mut leader.account, w.account.clone());
            let past = &mut leader.past_accounts;
            past.retain(|a| *a != old && *a != w.account);
            past.push(old);
        } else {
            let mut all = self.config.workers.iter_mut();
            let found = all.find(|x| x.session_id == w.session_id);
            found.context("unknown worker")?.account = w.account.clone();
        }
        self.save()
    }

    /// Accounts that workers of this leader may use, for every project. Workers that already use
    /// another account keep it.
    pub fn set_worker_accounts(&mut self, name: &str, projects: &[Project]) -> Result<()> {
        if let Some(p) = projects.iter().find(|p| p.worker_accounts.is_empty()) {
            let folder = p.path.file_name().unwrap_or_default();
            bail!("Pick an account for {}.", folder.to_string_lossy());
        }
        let found = self.config.leaders.iter_mut().find(|l| l.name == name);
        found.context("unknown leader")?.projects = projects.to_vec();
        self.save()
    }

    /// All leaders, most recently opened first.
    pub fn leaders(&self) -> Vec<Leader> {
        let mut leaders = self.config.leaders.clone();
        leaders.reverse();
        leaders.sort_by_key(|l| std::cmp::Reverse(l.opened_at));
        leaders
    }

    /// Save the choices, create the leader folder, and prepare its session.
    pub fn new_leader(&mut self, name: &str, choices: Choices) -> Result<Spec> {
        // Check the accounts first, before any folder is created.
        claude::spec(&self.home, &choices.leader_account)?;
        let projects = choices.projects.iter().filter(|p| p.enabled);
        let leader = Leader {
            name: self.create_leader_dir(name)?,
            title: None,
            account: choices.leader_account.clone(),
            session_id: uuid::Uuid::new_v4().to_string(),
            projects: projects.cloned().collect(),
            max_workers: choices.max_workers,
            past_accounts: Vec::new(),
            opened_at: now(),
        };
        let spec = self.leader_spec(&leader, true)?;
        self.config.choices = choices;
        self.config.leaders.push(leader);
        self.save()?;
        Ok(spec)
    }

    /// Undo the last leader if its session could not be opened.
    pub fn forget_last_leader(&mut self) -> Result<()> {
        if let Some(leader) = self.config.leaders.pop() {
            // Only succeeds for an empty folder, so no content is lost.
            let _ = fs::remove_dir(self.leader_dir(&leader.name));
        }
        self.save()
    }

    /// Reopen an old leader with its last conversation.
    pub fn resume_leader(&mut self, name: &str) -> Result<Spec> {
        let found = self.config.leaders.iter_mut().find(|l| l.name == name);
        let leader = found.with_context(|| format!("leader {name} does not exist"))?;
        leader.opened_at = now();
        let leader = leader.clone();
        let spec = self.leader_spec(&leader, false)?;
        fs::create_dir_all(&spec.cwd)?;
        self.save()?;
        Ok(spec)
    }

    /// Remove from the list, with its Claude conversations in all accounts. A folder with content
    /// is moved to `trash`, not deleted. Returns conversations that could not be deleted.
    pub fn delete_leader(&mut self, name: &str) -> Result<Vec<PathBuf>> {
        let count = self.workers(name).len();
        if count > 0 {
            let name = self.leader_title(name);
            bail!("{name} still has workers: {count}. Delete them first in F7 WORKER.");
        }
        let dir = self.leader_dir(name);
        let leader = self.config.leaders.iter().find(|l| l.name == name);
        let id = leader.context("unknown leader")?.session_id.clone();
        // Looked up while the folder still exists.
        let traces = claude::traces(&self.home, &dir, &id);
        // `remove_dir` only succeeds for an empty folder.
        if fs::remove_dir(&dir).is_err() && dir.exists() {
            let trash = self.base.join("trash");
            fs::create_dir_all(&trash)?;
            let mut target = trash.join(name);
            for n in 2.. {
                if !target.exists() {
                    break;
                }
                target = trash.join(format!("{name}-{n}"));
            }
            fs::rename(&dir, &target).context("cannot move the leader folder")?;
        }
        let _ = fs::remove_dir_all(self.images_dir(name));
        self.config.leaders.retain(|l| l.name != name);
        for planned in self.config.planned.values_mut() {
            planned.retain(|_, leader| leader != name);
        }
        self.save()?;
        // Last, so that a leader that is still in the list keeps its conversations.
        Ok(claude::erase(&traces).into_iter().cloned().collect())
    }

    pub fn leader_dir(&self, name: &str) -> PathBuf {
        self.base.join("leaders").join(name)
    }

    /// Pictures of issues for this leader. Outside its own folder, so that it cannot write there.
    pub fn images_dir(&self, name: &str) -> PathBuf {
        self.base.join("images").join(name)
    }

    /// Create a folder with that name, or name-2, name-3, if it is taken.
    fn create_leader_dir(&self, wanted: &str) -> Result<String> {
        let wanted = folder_name(wanted);
        if wanted.is_empty() {
            bail!("the leader name is empty");
        }
        fs::create_dir_all(self.base.join("leaders"))?;
        for n in 1.. {
            let name = match n {
                1 => wanted.clone(),
                n => format!("{wanted}-{n}"),
            };
            let mut all = self.config.leaders.iter();
            if all.any(|l| l.name == name || l.title() == name) {
                continue;
            }
            match fs::create_dir(self.leader_dir(&name)) {
                Ok(()) => return Ok(name),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e).context("cannot create the leader folder"),
            }
        }
        unreachable!("numbers never run out")
    }
}
