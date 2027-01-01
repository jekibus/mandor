//! Stored workers: which leader owns them, their project, account, and worktree.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use super::{Project, Store};
use crate::session::Spec;
use crate::text::folder_name;
use crate::worker;

/// The PR a worker continues.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pr {
    pub number: u64,
    /// The PR's branch on origin.
    pub branch: String,
}

/// The GitHub issues a worker works on. They can belong to another project than its code.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Issues {
    pub project: PathBuf,
    pub numbers: Vec<u64>,
}

impl Issues {
    pub fn text(&self) -> String {
        let numbers: Vec<_> = self.numbers.iter().map(|n| format!("#{n}")).collect();
        let project = self.project.file_name().unwrap_or_default();
        format!("Issues: {} of {}", numbers.join(", "), project.display())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Worker {
    pub name: String,
    pub leader: String,
    pub project: PathBuf,
    pub account: String,
    /// The local branch in the worktree.
    pub branch: String,
    /// Its other branches, from earlier issues. The worker can go back to them.
    #[serde(default)]
    pub earlier: Vec<String>,
    /// Set if the worker continues an existing PR.
    #[serde(default)]
    pub pr: Option<Pr>,
    /// The branch on origin that is the base and target of the PR.
    #[serde(default)]
    pub base: Option<String>,
    /// A project without a remote: `base` is a local branch.
    #[serde(default)]
    pub local: bool,
    pub worktree: PathBuf,
    pub session_id: String,
    #[serde(default)]
    pub issues: Option<Issues>,
}

impl Worker {
    /// The branch on origin that receives pushes.
    pub fn remote_branch(&self) -> &str {
        self.pr.as_ref().map_or(&self.branch, |pr| &pr.branch)
    }

    /// This branch belongs to the worker, now or earlier.
    pub fn holds(&self, branch: &str) -> bool {
        self.remote_branch() == branch || self.earlier.iter().any(|b| b == branch)
    }

    /// Branch name for display.
    pub fn branch_label(&self) -> String {
        match &self.pr {
            Some(pr) => format!("{} (PR #{})", pr.branch, pr.number),
            None => self.branch.clone(),
        }
    }

    pub fn works_on(&self, project: &Path, issue: u64) -> bool {
        let issues = self.issues.as_ref().filter(|i| i.project == project);
        issues.is_some_and(|i| i.numbers.contains(&issue))
    }
}

/// A request for a new worker from the leader.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Task {
    pub project: String,
    pub name: String,
    pub account: Option<String>,
    pub branch: Option<String>,
    pub base: Option<String>,
    /// The PR to continue.
    pub pr: Option<u64>,
    pub prompt: String,
    /// Empty: not for an issue. Absent only for a worker that continues a PR.
    pub issues: Option<Vec<u64>>,
    /// Where the issues are, if not in `project`.
    pub issue_project: Option<String>,
}

impl Store {
    pub fn workers(&self, leader: &str) -> Vec<Worker> {
        let all = self.config.workers.iter();
        all.filter(|w| w.leader == leader).cloned().collect()
    }

    pub fn all_workers(&self) -> &[Worker] {
        &self.config.workers
    }

    /// Remember that these issues were sent to a leader to plan.
    pub fn plan(&mut self, leader: &str, project: &Path, issues: &[u64]) -> Result<()> {
        let planned = self.config.planned.entry(project.into()).or_default();
        planned.extend(issues.iter().map(|n| (*n, leader.to_string())));
        self.save()
    }

    pub fn planned(&self, project: &Path, issue: u64) -> bool {
        let planned = self.config.planned.get(project);
        planned.is_some_and(|p| p.contains_key(&issue))
    }

    /// The commands that were only for this worker go too.
    pub fn forget_worker(&mut self, id: &str) -> Result<()> {
        for runs in self.config.runs.values_mut() {
            runs.retain(|r| r.worker.as_deref() != Some(id));
        }
        self.config.workers.retain(|w| w.session_id != id);
        self.save()
    }

    /// The base branch the user last chose in this project.
    pub fn last_base(&self, project: &Path) -> Option<String> {
        self.config.bases.get(project).cloned()
    }

    /// Where the user's last PR went, or else the last base branch.
    pub fn last_target(&self, project: &Path) -> Option<String> {
        let target = self.config.targets.get(project).cloned();
        target.or_else(|| self.last_base(project))
    }

    pub fn set_target(&mut self, project: &Path, branch: &str) -> Result<()> {
        let targets = &mut self.config.targets;
        targets.insert(project.to_path_buf(), branch.into());
        self.save()
    }

    pub fn worker_by_id(&self, id: &str) -> Option<&Worker> {
        self.config.workers.iter().find(|w| w.session_id == id)
    }

    /// A leader's project, looked up by its full path or folder name.
    fn project(&self, leader: &str, wanted: &str) -> Result<&Project> {
        let found = self.config.leaders.iter().find(|l| l.name == leader);
        let projects = &found.context("unknown leader")?.projects;
        let same = |p: &&Project| {
            p.path == Path::new(wanted) || p.path.file_name().is_some_and(|n| n == wanted)
        };
        let mut matches = projects.iter().filter(same);
        match (matches.next(), matches.next()) {
            (Some(project), None) => Ok(project),
            (Some(_), Some(_)) => bail!("several projects are named {wanted}, use the full path"),
            (None, _) => bail!("project {wanted} is not selected for this leader"),
        }
    }

    /// Folder of a leader's project.
    pub fn project_path(&self, leader: &str, wanted: &str) -> Result<PathBuf> {
        self.project(leader, wanted).map(|p| p.path.clone())
    }

    /// Accounts checked for that project.
    pub fn worker_accounts(&self, leader: &str, project: &Path) -> Vec<String> {
        let found = self.project(leader, &project.to_string_lossy());
        found.map_or(Vec::new(), |p| p.worker_accounts.clone())
    }

    /// All project folders of a leader.
    pub fn projects(&self, leader: &str) -> Vec<PathBuf> {
        let mut all = self.config.leaders.iter();
        let found = all.find(|l| l.name == leader);
        let projects = found.into_iter().flat_map(|l| &l.projects);
        projects.map(|p| p.path.clone()).collect()
    }

    /// Check a request and decide its account. `open` are the workers that are open now.
    pub fn check_task(&self, leader: &str, task: &Task, open: &[Worker]) -> Result<Worker> {
        let project = self.project(leader, &task.project)?;
        let found = self.config.leaders.iter().find(|l| l.name == leader);
        let max = usize::from(found.map_or(0, |l| l.max_workers));
        if open.iter().filter(|w| w.leader == leader).count() >= max {
            bail!("{max} workers are already running, wait or stop one of them");
        }
        if task.prompt.trim().is_empty() {
            bail!("the worker's task is empty");
        }
        let used: Vec<String> = open.iter().map(|w| w.account.clone()).collect();
        let allowed = &project.worker_accounts;
        let account = match &task.account {
            Some(name) if allowed.contains(name) => name,
            Some(name) => bail!("account {name} is not checked for this project"),
            None => {
                worker::pick_account(allowed, &used).context("there is no worker account yet")?
            }
        };
        let name = folder_name(&task.name);
        let folder = project.path.file_name().and_then(|n| n.to_str());
        let folder = folder_name(folder.unwrap_or("project"));
        if name.is_empty() {
            bail!("the worker name is empty");
        }
        let worktree = self.base.join("worktrees").join(folder).join(&name);
        if worktree.exists() || self.config.workers.iter().any(|w| w.worktree == worktree) {
            bail!("worker name {name} is taken, pick another");
        }
        let branch = task.branch.clone();
        if task.pr.is_some() && (branch.is_some() || task.base.is_some()) {
            bail!("--pr already sets the branch and base, leave out --branch and --base");
        }
        // A separate local name, because the user may have the PR branch open in the main folder.
        let branch = branch.unwrap_or_else(|| match task.pr {
            Some(number) => format!("mandor/pr-{number}-{name}"),
            None => format!("mandor/{name}"),
        });
        let names = [Some(&branch), task.base.as_ref()];
        if names
            .iter()
            .flatten()
            .any(|n| n.is_empty() || n.starts_with('-'))
        {
            bail!("invalid branch name");
        }
        let numbers = task.issues.clone().unwrap_or_default();
        let issues = match &task.issue_project {
            _ if numbers.is_empty() => None,
            Some(name) => Some(self.project_path(leader, name)?),
            None => Some(project.path.clone()),
        };
        Ok(Worker {
            issues: issues.map(|project| Issues { project, numbers }),
            branch,
            earlier: Vec::new(),
            pr: None,
            base: task.base.clone(),
            local: false,
            name,
            leader: leader.into(),
            project: project.path.clone(),
            account: account.clone(),
            worktree,
            session_id: uuid::Uuid::new_v4().to_string(),
        })
    }

    /// The worker's folder is on this branch now.
    pub fn set_branch(&mut self, id: &str, branch: &str) -> Result<()> {
        let mut all = self.config.workers.iter_mut();
        let found = all.find(|w| w.session_id == id);
        let w = found.context("this worker is gone")?;
        let old = std::mem::replace(&mut w.branch, branch.into());
        w.earlier.retain(|b| b != branch);
        w.earlier.push(old);
        self.save()
    }

    /// Save a worker whose worktree has been created, and prepare its session.
    pub fn new_worker(&mut self, worker: Worker, prompt: &str) -> Result<Spec> {
        let mut spec = self.worker_spec(&worker, true)?;
        // After "--", a task that starts with "-" is not read as an option.
        spec.args.extend(["--".into(), prompt.into()]);
        // The target of someone else's PR is not the user's choice.
        if let Some(base) = worker.base.as_ref().filter(|_| worker.pr.is_none()) {
            let project = worker.project.clone();
            self.config.bases.insert(project, base.clone());
        }
        // From here on the worker itself marks these issues.
        if let Some(issues) = &worker.issues
            && let Some(planned) = self.config.planned.get_mut(&issues.project)
        {
            planned.retain(|n, _| !issues.numbers.contains(n));
        }
        self.config.workers.push(worker);
        self.save()?;
        Ok(spec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Choices;

    #[test]
    fn checks_worker_requests() {
        let home = crate::tests::temp_dir();
        std::fs::create_dir_all(home.join(".claude-job")).unwrap();
        let mut store = Store::load(&home, &home.join(".mandor")).unwrap();
        let project = Project {
            path: "/work/shop".into(),
            enabled: true,
            worker_accounts: vec!["job".into(), "sc".into()],
        };
        let choices = Choices {
            leader_account: "job".into(),
            projects: vec![project],
            max_workers: 2,
        };
        store.new_leader("alfa", choices).unwrap();
        let task = |project: &str, account: Option<&str>| Task {
            project: project.into(),
            name: "Fix Login".into(),
            account: account.map(String::from),
            prompt: "fix".into(),
            ..Task::default()
        };
        let first = store.check_task("alfa", &task("shop", None), &[]).unwrap();
        assert_eq!(first.account, "job");
        assert!(
            first
                .worktree
                .starts_with(home.join(".mandor/worktrees/shop"))
        );
        let open = [first];
        let second = store.check_task("alfa", &task("/work/shop", None), &open);
        let second = second.unwrap();
        assert_eq!(second.account, "sc");
        let error = |leader: &str, task: Task, open: &[Worker]| {
            store
                .check_task(leader, &task, open)
                .unwrap_err()
                .to_string()
        };
        assert!(error("alfa", task("other", None), &[]).contains("not selected"));
        assert!(error("alfa", task("shop", Some("me")), &[]).contains("not checked"));
        assert!(error("beta", task("shop", None), &[]).contains("unknown leader"));
        let full = [open[0].clone(), second];
        assert!(error("alfa", task("shop", None), &full).contains("2 workers are already"));
    }
}
