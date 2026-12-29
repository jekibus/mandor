//! What Claude Code stores for one work folder: conversations and session data.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};

use super::{accounts, config_dir, data_dir};

/// Folders with the data of each conversation, named after its ID.
const PER_ID: [&str; 4] = ["file-history", "session-env", "tasks", "todos"];

/// Collect before the folder is deleted, from all accounts, because a worker may have moved.
/// `id` is its first conversation.
pub fn traces(home: &Path, cwd: &Path, id: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let real = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    for account in accounts(home) {
        let dir = data_dir(home, &account, cwd);
        let files = fs::read_dir(&dir).into_iter().flatten().flatten();
        for file in files.map(|e| e.path()) {
            let name = file.file_stem().and_then(|n| n.to_str());
            let Some(name) = name.filter(|_| file.extension().is_some_and(|e| e == "jsonl")) else {
                continue;
            };
            // Another folder can have the same data name, for example `a-b` and `a/b`.
            if name != id && !belongs(&file, &[cwd, &real]) {
                continue;
            }
            let base = config_dir(home, &account);
            found.extend(PER_ID.map(|kind| base.join(kind).join(name)));
            found.push(dir.join(name));
            found.push(file);
        }
        // Only removed if it is empty.
        found.push(dir);
    }
    found
}

fn belongs(file: &Path, folders: &[&Path]) -> bool {
    let Ok(file) = File::open(file) else {
        return false;
    };
    let mut lines = BufReader::new(file).lines().map_while(Result::ok);
    let cwd = lines.find_map(|line| {
        let line: serde_json::Value = serde_json::from_str(&line).ok()?;
        Some(PathBuf::from(line.get("cwd")?.as_str()?))
    });
    cwd.is_some_and(|cwd| folders.iter().any(|f| cwd.starts_with(f)))
}

/// Returns what could not be deleted.
pub fn erase(traces: &[PathBuf]) -> Vec<&PathBuf> {
    let failed = |path: &&PathBuf| {
        let Ok(kind) = fs::symlink_metadata(path) else {
            return false;
        };
        let parent = path.parent().and_then(|p| p.file_name());
        let result = match kind.is_dir() {
            true if parent.is_some_and(|p| p == "projects") => match fs::remove_dir(path) {
                Err(e) if e.kind() == io::ErrorKind::DirectoryNotEmpty => Ok(()),
                other => other,
            },
            true => fs::remove_dir_all(path),
            false => fs::remove_file(path),
        };
        result.is_err()
    };
    traces.iter().filter(failed).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erases_only_this_folder() {
        let home = crate::tests::temp_dir().canonicalize().unwrap();
        let (mine, other) = (home.join("w/a/b"), home.join("w/a-b"));
        let base = home.join(".claude-job");
        fs::create_dir_all(&mine).unwrap();
        fs::create_dir_all(home.join(".claude-me")).unwrap();
        // Both folders use the same data location.
        let dir = data_dir(&home, "job", &mine);
        assert_eq!(dir, data_dir(&home, "job", &other));
        fs::create_dir_all(dir.join("one/subagents")).unwrap();
        let line = |cwd: &Path| format!("{{\"type\":\"mode\"}}\n{{\"cwd\":{cwd:?}}}\n");
        fs::write(dir.join("one.jsonl"), line(&mine)).unwrap();
        fs::write(dir.join("two.jsonl"), line(&other)).unwrap();
        // A first conversation that has no content yet.
        fs::write(dir.join("first.jsonl"), "{}").unwrap();
        for name in ["one", "two"] {
            fs::create_dir_all(base.join("file-history").join(name)).unwrap();
        }
        let found = traces(&home, &mine, "first");
        fs::remove_dir_all(&mine).unwrap();
        assert!(erase(&found).is_empty());
        let names = |dir: &Path| -> Vec<_> {
            let all = fs::read_dir(dir).unwrap().flatten();
            all.map(|e| e.file_name().into_string().unwrap()).collect()
        };
        assert_eq!(names(&dir), ["two.jsonl"]);
        assert_eq!(names(&base.join("file-history")), ["two"]);

        assert!(erase(&traces(&home, &other, "x")).is_empty());
        assert!(!dir.exists());
    }
}
