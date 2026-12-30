//! Workers: their own worktree, and a sandbox that refuses commit, push, and PRs.

pub mod fetch;
pub mod init;
pub mod packages;
mod sandbox;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

pub use self::sandbox::{Link, leader_settings, settings};
use crate::store::Worker;

/// Location of a project's repo.
pub struct Repo {
    pub root: PathBuf,
    /// The main `.git` folder, shared by all worktrees.
    pub git: PathBuf,
}

/// Run git and take its output. Hooks are off, because they could come from a worker.
pub fn git(dir: &Path, args: &[&str]) -> Result<String> {
    git_with(dir, args, &[])
}

pub fn git_command(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    for option in [
        "core.hooksPath=/dev/null",
        "core.fsmonitor=false",
        "submodule.recurse=false",
    ] {
        cmd.args(["-c", option]);
    }
    // A password prompt would break Mandor's screen, so it simply counts as a failure.
    cmd.env("GIT_TERMINAL_PROMPT", "0")
        .env("SSH_ASKPASS", "/usr/bin/false");
    cmd.env("SSH_ASKPASS_REQUIRE", "force").stdin(Stdio::null());
    cmd.arg("-C").arg(dir);
    cmd
}

pub fn git_with(dir: &Path, args: &[&str], env: &[(&str, &Path)]) -> Result<String> {
    let mut cmd = git_command(dir);
    let out = cmd.envs(env.iter().copied()).args(args).output();
    let out = out.context("cannot run git")?;
    if !out.status.success() {
        bail!("git: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into())
}

pub fn repo(project: &Path) -> Result<Repo> {
    let path = |args: &[&str]| -> Result<PathBuf> {
        let text = git(project, args)?;
        Ok(PathBuf::from(text.trim_end_matches('\n')).canonicalize()?)
    };
    Ok(Repo {
        root: path(&["rev-parse", "--show-toplevel"])?,
        git: path(&["rev-parse", "--path-format=absolute", "--git-common-dir"])?,
    })
}

/// Create a worktree with a new branch, then copy the `.env*` files. Starts from the latest
/// `origin/<base>`, from the branch of a continued PR, or from the last commit in the main folder if `base` is empty.
pub fn create_worktree(repo: &Repo, w: &Worker) -> Result<()> {
    let parent = w.worktree.parent().context("invalid worktree folder")?;
    fs::create_dir_all(parent)?;
    let path = w
        .worktree
        .to_str()
        .context("invalid worktree folder name")?;
    git(&repo.root, &["check-ref-format", "--branch", &w.branch]).context("invalid branch name")?;
    let fetch = |branch: &str| -> Result<String> {
        let name = format!("refs/remotes/origin/{branch}");
        let spec = format!("+refs/heads/{branch}:{name}");
        git(&repo.root, &["fetch", "-q", "origin", &spec])?;
        Ok(name)
    };
    let start = match &w.base {
        _ if w.pr.is_some() => fetch(w.remote_branch())?,
        Some(base) if w.local => format!("refs/heads/{base}"),
        Some(base) => fetch(base)?,
        None => "HEAD".into(),
    };
    // Without tracking, so that a push never goes to the base branch.
    let add = [
        "worktree",
        "add",
        "-q",
        "--no-track",
        "-b",
        &w.branch,
        path,
        &start,
    ];
    git(&repo.root, &add)?;
    copy_env(&repo.root, &w.worktree)
}

/// Only `.env*` files that git ignores. Tracked ones are already in the worktree.
fn copy_env(from: &Path, to: &Path) -> Result<()> {
    let base = [
        "ls-files",
        "-z",
        "--others",
        "--exclude-standard",
        "--directory",
    ];
    let mut found = git(from, &base)?;
    found += &git(from, &[&base[..], &["--ignored"]].concat())?;
    for name in found.split('\0') {
        let file = Path::new(name).file_name().and_then(|n| n.to_str());
        let source = from.join(name);
        let target = to.join(name);
        if file.is_some_and(|n| n.starts_with(".env")) && source.is_file() && !target.exists() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::copy(&source, &target).with_context(|| format!("cannot copy {name}"))?;
        }
    }
    Ok(())
}

/// The account with the fewest workers. On a tie, the order of the checked ones decides.
pub fn pick_account<'a>(allowed: &'a [String], used: &[String]) -> Option<&'a String> {
    let count = |name: &String| used.iter().filter(|u| *u == name).count();
    allowed.iter().min_by_key(|name| count(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktree_gets_env_files_only() {
        let dir = crate::tests::temp_dir().canonicalize().unwrap();
        let project = dir.join("project");
        fs::create_dir_all(project.join("api")).unwrap();
        fs::create_dir_all(project.join("node_modules/x")).unwrap();
        git(&project, &["init", "-q"]).unwrap();
        fs::write(project.join(".gitignore"), ".env*\nnode_modules\n").unwrap();
        fs::write(project.join("api/code"), "old").unwrap();
        git(&project, &["add", "."]).unwrap();
        let user = [
            "-c",
            "user.name=test",
            "-c",
            "user.email=test@example.invalid",
        ];
        git(&project, &[&user[..], &["commit", "-qm", "first"]].concat()).unwrap();
        fs::write(project.join("api/.env.local"), "SECRET=1").unwrap();
        fs::write(project.join("node_modules/x/.env"), "never").unwrap();
        fs::write(project.join("api/code"), "uncommitted").unwrap();

        let repo = repo(&project.join("api")).unwrap();
        assert_eq!(repo.root, project);
        assert_eq!(repo.git, project.join(".git"));
        let target = dir.join("worktrees/one");
        let worker = Worker {
            branch: "mandor/one".into(),
            worktree: target.clone(),
            ..Default::default()
        };
        create_worktree(&repo, &worker).unwrap();
        let read = |name: &str| fs::read_to_string(target.join(name)).unwrap();
        assert_eq!(read("api/.env.local"), "SECRET=1");
        assert_eq!(read("api/code"), "old");
        assert!(!target.join("node_modules").exists());
        // A name that is already taken is refused, not overwritten.
        assert!(create_worktree(&repo, &worker).is_err());
    }

    #[test]
    fn shares_accounts_evenly() {
        let names = |list: &[&str]| -> Vec<String> { list.iter().map(|s| s.to_string()).collect() };
        let allowed = names(&["job", "sc"]);
        let pick = |used: &[&str]| pick_account(&allowed, &names(used)).unwrap().clone();
        assert_eq!(pick(&[]), "job");
        assert_eq!(pick(&["job"]), "sc");
        assert_eq!(pick(&["job", "sc", "me"]), "job");
        assert_eq!(pick_account(&[], &[]), None);
    }
}
