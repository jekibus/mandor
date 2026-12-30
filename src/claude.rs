//! Claude Code accounts and conversations stored on this laptop.

mod answer;
mod traces;

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};

pub use self::answer::last_answer;
pub use self::traces::{erase, traces};
use crate::session::Spec;

/// Accounts from the `~/.claude-<name>` folders.
pub fn accounts(home: &Path) -> Vec<String> {
    let entries = fs::read_dir(home).into_iter().flatten().flatten();
    let mut names: Vec<String> = entries
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            Some(
                e.file_name()
                    .to_str()?
                    .strip_prefix(".claude-")?
                    .to_string(),
            )
        })
        .collect();
    names.sort();
    names
}

pub fn config_dir(home: &Path, account: &str) -> PathBuf {
    home.join(format!(".claude-{account}"))
}

/// A Claude session for an account, in the current folder.
pub fn spec(home: &Path, account: &str) -> Result<Spec> {
    let dir = config_dir(home, account);
    if account.is_empty() || !dir.is_dir() {
        bail!(
            "account '{account}' does not exist: {} not found",
            dir.display()
        );
    }
    Ok(Spec {
        name: account.into(),
        program: "claude".into(),
        args: Vec::new(),
        env: vec![
            ("CLAUDE_CONFIG_DIR".into(), dir.to_string_lossy().into()),
            // Fullscreen mode: only messages scroll; the input and statusline stay in place.
            ("CLAUDE_CODE_NO_FLICKER".into(), "1".into()),
        ],
        cwd: std::env::current_dir()?,
        leader: None,
        worker: None,
        tab_of: None,
    })
}

/// Claude Code's data folder for a path, where conversations and memory are stored.
fn data_dir(home: &Path, account: &str, path: &Path) -> PathBuf {
    // Its name comes from the path, with anything but letters and digits turned into "-".
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let safe = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
    let folder: String = path.to_string_lossy().chars().map(safe).collect();
    config_dir(home, account).join("projects").join(folder)
}

/// Project memory for this account, if any. `root` is the main folder of the repo.
pub fn memory(home: &Path, account: &str, root: &Path) -> Option<PathBuf> {
    let dir = data_dir(home, account, root).join("memory");
    dir.join("MEMORY.md").is_file().then_some(dir)
}

/// ID of the last conversation in a folder. It can differ from the first ID,
/// for example after `/clear`. A conversation without messages cannot be resumed.
pub fn last_conversation(home: &Path, account: &str, cwd: &Path) -> Option<String> {
    let dir = data_dir(home, account, cwd);
    let entries = fs::read_dir(dir).ok()?.flatten();
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
        .collect();
    files.sort();
    let last = files.into_iter().rev().find(|(_, p)| has_message(p))?.1;
    Some(last.file_stem()?.to_str()?.to_string())
}

/// Copy the last conversation in `cwd` to another account. The old one is not changed.
pub fn copy_conversation(home: &Path, from: &str, to: &str, cwd: &Path) -> Result<()> {
    // There has been no conversation yet, so there is nothing to copy.
    let Some(id) = last_conversation(home, from, cwd) else {
        return Ok(());
    };
    let (old, new) = (data_dir(home, from, cwd), data_dir(home, to, cwd));
    let file = format!("{id}.jsonl");
    let size = |dir: &Path| fs::metadata(dir.join(&file)).map_or(0, |m| m.len());
    if size(&new) > size(&old) {
        bail!("account {to} already has a longer copy of this conversation");
    }
    fs::create_dir_all(&new)?;
    fs::copy(old.join(&file), new.join(&file)).context("cannot copy the conversation")?;
    // Long outputs and subagent conversations are stored in a folder of the same name.
    copy_dir(&old.join(&id), &new.join(&id))
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    let Ok(entries) = fs::read_dir(from) else {
        return Ok(());
    };
    fs::create_dir_all(to)?;
    for entry in entries.flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn has_message(file: &Path) -> bool {
    let Ok(file) = File::open(file) else {
        return false;
    };
    let mut lines = BufReader::new(file).lines().map_while(Result::ok);
    lines.any(|l| l.contains(r#""type":"user""#))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_latest_conversation_with_messages() {
        let home = crate::tests::temp_dir().canonicalize().unwrap();
        let cwd = home.join("work_1.2");
        fs::create_dir_all(&cwd).unwrap();
        assert_eq!(last_conversation(&home, "job", &cwd), None);

        let name = cwd.to_string_lossy().replace(['/', '.', '_'], "-");
        let dir = home.join(".claude-job/projects").join(name);
        fs::create_dir_all(&dir).unwrap();
        let user = "{\"type\":\"mode\"}\n{\"type\":\"user\"}\n";
        for (id, text, age) in [("old", user, 20), ("new", user, 10), ("empty", "{}", 0)] {
            let path = dir.join(format!("{id}.jsonl"));
            fs::write(&path, text).unwrap();
            let time = SystemTime::now() - std::time::Duration::from_secs(age);
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(time)
                .unwrap();
        }
        assert_eq!(
            last_conversation(&home, "job", &cwd).as_deref(),
            Some("new")
        );
    }
}
