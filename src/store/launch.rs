//! Arguments for running Claude Code as a leader or worker.

use std::path::{Path, PathBuf};

use anyhow::Result;

use super::{Leader, Store, Worker};
use crate::session::Spec;
use crate::worker::Link;
use crate::{claude, command, secrets, statusline, trust, worker};

impl Store {
    /// Resume the last conversation in that folder. `fresh` is for a newly created one, because
    /// its folder can reuse an old name that was deleted.
    pub(super) fn conversation(
        &self,
        account: &str,
        cwd: &Path,
        id: &str,
        fresh: bool,
    ) -> [String; 2] {
        let last = || claude::last_conversation(&self.home, account, cwd);
        match (!fresh).then(last).flatten() {
            Some(last) => ["--resume".into(), last],
            None => ["--session-id".into(), id.into()],
        }
    }

    pub(super) fn leader_spec(&self, leader: &Leader, fresh: bool) -> Result<Spec> {
        let mut spec = claude::spec(&self.home, &leader.account)?;
        spec.cwd = self.leader_dir(&leader.name);
        spec.name = format!("{} {}", leader.title(), leader.account);
        spec.leader = Some(leader.name.clone());
        let args = self.conversation(&leader.account, &spec.cwd, &leader.session_id, fresh);
        spec.args = args.to_vec();
        if let Some(link) = &self.link {
            self.lead(&mut spec, leader, link)?;
        }
        // Projects whose folder was moved or deleted are skipped.
        let projects = leader.projects.iter().filter(|p| p.path.is_dir());
        let mut trusted: Vec<_> = projects.clone().map(|p| trust::root(&p.path)).collect();
        // Covers every leader folder, because they are not repos.
        trusted.extend(self.leader_dir("").canonicalize());
        self.trust(&leader.account, &trusted);
        for p in projects {
            spec.args.push("--add-dir".into());
            spec.args.push(p.path.to_string_lossy().into());
        }
        Ok(spec)
    }

    pub fn secrets(&self) -> Vec<PathBuf> {
        secrets::paths(&self.home, &self.base)
    }

    /// The user picked these folders for this account. If it cannot be saved, Claude Code asks.
    fn trust(&self, account: &str, folders: &[PathBuf]) {
        let _ = trust::add(&claude::config_dir(&self.home, account), folders);
    }

    /// Limit the leader to reading, and tell it how to use workers.
    pub(super) fn lead(&self, spec: &mut Spec, leader: &Leader, link: &Link) -> Result<()> {
        let worktrees = self.base.join("worktrees");
        std::fs::create_dir_all(&worktrees)?;
        let images = self.images_dir(&leader.name);
        let mut locked = vec![worktrees.clone(), images.clone()];
        let mut memories = Vec::new();
        for project in &leader.projects {
            locked.push(project.path.clone());
            if let Ok(repo) = worker::repo(&project.path) {
                let memory = |account: &String| claude::memory(&self.home, account, &repo.root);
                memories.extend(memory(&leader.account));
                // Accounts are picked by their limits, so the notes of the others count too.
                // They are only read, not copied and not changed.
                let others = project.worker_accounts.iter().chain(&leader.past_accounts);
                for dir in others.filter(|a| **a != leader.account).filter_map(memory) {
                    if !locked.contains(&dir) {
                        memories.push(dir.clone());
                        locked.push(dir);
                    }
                }
                locked.extend([repo.root, repo.git]);
            }
        }
        // Worktrees only need to be readable. Through `--add-dir`, Claude asks whether the folder is
        // trusted every time the leader is opened.
        let readable = [&memories[..], &[worktrees, images]].concat();
        let mut settings =
            worker::leader_settings(&locked, &readable, &self.secrets(), &link.socket);
        settings["hooks"] = link.hooks(true);
        let personal = statusline::personal(&claude::config_dir(&self.home, &leader.account));
        settings["statusLine"] = link.status_line(personal);
        let settings = settings.to_string();
        let guide = command::guide(&link.program, &memories) + &self.language().guide();
        let args = [
            "--settings",
            &settings,
            // Without this a reopened leader goes back to manual mode.
            "--permission-mode",
            "auto",
            "--append-system-prompt",
            &guide,
        ];
        spec.args.extend(args.map(String::from));
        // Without this CLAUDE.md from `--add-dir` is not read.
        let name = "CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD";
        spec.env.push((name.into(), "1".into()));
        Ok(())
    }

    pub fn worker_spec(&self, w: &Worker, fresh: bool) -> Result<Spec> {
        let repo = worker::repo(&w.project)?;
        let mut spec = claude::spec(&self.home, &w.account)?;
        self.trust(&w.account, &[trust::root(&w.project)]);
        spec.name = format!("{} {}", w.name, w.account);
        spec.cwd = w.worktree.clone();
        let [flag, id] = self.conversation(&w.account, &w.worktree, &w.session_id, fresh);
        let mut settings = worker::settings(&repo, &w.worktree, &self.secrets());
        spec.worker = Some(w.session_id.clone());
        if let Some(link) = &self.link {
            settings["hooks"] = link.hooks(false);
            // The only personal setting a worker gets. It changes nothing about its limits.
            let personal = statusline::personal(&claude::config_dir(&self.home, &w.account));
            settings["statusLine"] = link.status_line(personal);
        }
        let settings = settings.to_string();
        let guide = command::WORKER_GUIDE.to_string() + &self.language().guide();
        let args = [
            &flag,
            &id,
            "--settings",
            &settings,
            // Personal settings can open up the sandbox, and MCP runs outside it.
            "--setting-sources",
            "project",
            "--strict-mcp-config",
            // Like the leader. The sandbox and the denied paths still apply.
            "--permission-mode",
            "auto",
            "--append-system-prompt",
            &guide,
        ];
        spec.args = args.map(String::from).to_vec();
        Ok(spec)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn worker_gets_only_the_statusline_of_personal_settings() {
        let home = crate::tests::temp_dir().canonicalize().unwrap();
        let project = home.join("shop");
        fs::create_dir_all(&project).unwrap();
        worker::git(&project, &["init", "-q"]).unwrap();
        fs::create_dir_all(home.join(".claude-job")).unwrap();
        let personal =
            r#"{"statusLine":{"type":"command","command":"mine","padding":2},"env":{"A":"1"}}"#;
        fs::write(home.join(".claude-job/settings.json"), personal).unwrap();
        let mut store = Store::load(&home, &home.join(".mandor")).unwrap();
        store.link = Some(Link::new(&home.join("socket")).unwrap());
        let w = Worker {
            account: "job".into(),
            worktree: project.clone(),
            project,
            ..Worker::default()
        };
        let args = store.worker_spec(&w, true).unwrap().args;
        let at = args.iter().position(|a| a == "--settings").unwrap();
        let settings: serde_json::Value = serde_json::from_str(&args[at + 1]).unwrap();
        // Through Mandor, which then runs the user's own command.
        let line = &settings["statusLine"];
        assert!(line["command"].as_str().unwrap().ends_with(" statusline"));
        assert_eq!(line["padding"], 2);
        assert!(settings.get("env").is_none());
        let sources = args.iter().position(|a| a == "--setting-sources").unwrap();
        assert_eq!(args[sources + 1], "project");
    }
}
