//! Mark folders the user picked as trusted in an account's `.claude.json`, so that Claude Code does
//! not ask about them again every time a leader or worker is opened.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::worker;

const KEY: &str = "hasTrustDialogAccepted";
const TRIES: u32 = 20;
const PAUSE: Duration = Duration::from_millis(50);

/// The folder Claude Code asks about: the main folder of a repo, also for its worktrees.
/// Trust on a parent folder does not cover a repo below it.
pub fn root(project: &Path) -> PathBuf {
    let Ok(repo) = worker::repo(project) else {
        return project.canonicalize().unwrap_or_else(|_| project.into());
    };
    match repo.git.parent() {
        Some(main) if repo.git.ends_with(".git") => main.into(),
        _ => repo.root,
    }
}

/// Running Claudes write this file too, so it is changed under the same lock they use. If anything
/// is unusual nothing is written, and Claude Code simply asks as before.
pub fn add(config_dir: &Path, folders: &[PathBuf]) -> Result<()> {
    let file = config_dir.join(".claude.json").canonicalize()?;
    if missing(&read(&file)?, folders).is_empty() {
        return Ok(());
    }
    let _lock = Lock::take(&file)?;
    let mut config = read(&file)?;
    let missing = missing(&config, folders);
    let config_map = config.as_object_mut().context("not an object")?;
    let projects = config_map.entry("projects").or_insert_with(|| json!({}));
    let projects = projects.as_object_mut().context("unknown projects")?;
    for folder in missing {
        let entry = projects.entry(folder).or_insert_with(|| json!({}));
        let entry = entry.as_object_mut().context("unknown project")?;
        entry.insert(KEY.into(), true.into());
    }
    replace(&file, &serde_json::to_vec_pretty(&config)?)
}

fn read(file: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(file)?)?)
}

fn missing(config: &Value, folders: &[PathBuf]) -> Vec<String> {
    let names = folders.iter().filter_map(|f| f.to_str());
    let new = names.filter(|name| config["projects"][*name][KEY] != true);
    new.map(String::from).collect()
}

/// Replaced in one step, so that nobody reads half a file. It can hold secrets: same permissions.
fn replace(file: &Path, bytes: &[u8]) -> Result<()> {
    let temp = file.with_extension(format!("json.mandor-{}.tmp", std::process::id()));
    let write = || -> Result<()> {
        let mut options = OpenOptions::new();
        let mut out = options
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        out.write_all(bytes)?;
        out.sync_all()?;
        let mode = fs::metadata(file)?.permissions().mode();
        fs::set_permissions(&temp, fs::Permissions::from_mode(mode))?;
        Ok(fs::rename(&temp, file)?)
    };
    let done = write();
    if done.is_err() {
        let _ = fs::remove_file(&temp);
    }
    done
}

/// Claude Code's own lock: a folder next to the file.
struct Lock(PathBuf);

impl Lock {
    fn take(file: &Path) -> Result<Self> {
        let dir = file.with_extension("json.lock");
        for _ in 0..TRIES {
            if fs::create_dir(&dir).is_ok() {
                return Ok(Self(dir));
            }
            sleep(PAUSE);
        }
        bail!("{} is in use", file.display())
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(text: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mandor-trust-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(".claude.json");
        fs::write(&file, text).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        (dir, file)
    }

    #[test]
    fn only_adds_the_missing_mark() {
        let old = r#"{"z":1.10,"projects":{"/a":{"cost":0.1234567890123456,"hasTrustDialogAccepted":false}},"b":[]}"#;
        let (dir, file) = account(old);
        add(&dir, &["/a".into(), "/new".into()]).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        let mut want: Value = serde_json::from_str(old).unwrap();
        want["projects"]["/a"][KEY] = true.into();
        want["projects"]["/new"] = json!({ KEY: true });
        assert_eq!(text, serde_json::to_string_pretty(&want).unwrap());
        // The order and the numbers of the other settings are kept.
        assert!(text.find("\"z\"") < text.find("\"b\""));
        assert!(text.contains("0.1234567890123456"));
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn leaves_the_file_alone_when_unsure() {
        for text in ["{broken", "[]", r#"{"projects":[]}"#] {
            let (dir, file) = account(text);
            assert!(add(&dir, &["/a".into()]).is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
            fs::remove_dir_all(dir).unwrap();
        }
        // Someone else is writing it.
        let (dir, file) = account("{}");
        fs::create_dir(dir.join(".claude.json.lock")).unwrap();
        assert!(add(&dir, &["/a".into()]).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "{}");
        assert!(dir.join(".claude.json.lock").is_dir());
        fs::remove_dir_all(dir).unwrap();
    }
}
