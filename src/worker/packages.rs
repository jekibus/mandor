//! Prepares `node_modules` for a worktree with a space-saving copy: its content shares disk space
//! with the main folder until one of them changes. Never makes a full copy.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::Result;

use super::git;

const FOLDER: &str = "node_modules";
const LOCKS: [&str; 6] = [
    "bun.lock",
    "bun.lockb",
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
];
/// Caches contain the main folder's path, so the worker creates them again.
const CACHES: [&str; 3] = [".cache", ".vite", ".vite-temp"];

/// Copy from the main folder. Returns a note for the worker, empty if it is not a Node project.
pub fn prepare(from: &Path, to: &Path) -> Result<String> {
    let found = git(to, &["ls-files", "-z", "--", ":(glob)**/package.json"])?;
    let folders = found.split('\0').filter(|n| !n.is_empty());
    let folders: Vec<PathBuf> = folders
        .filter_map(|n| Some(Path::new(n).parent()?.to_path_buf()))
        .collect();
    if folders.is_empty() {
        return Ok(String::new());
    }
    let mut copied = false;
    for folder in &folders {
        let name = folder.join(FOLDER);
        let (source, target) = (from.join(&name), to.join(&name));
        // Symlinks are skipped, because their content does not belong to this folder.
        let real = fs::symlink_metadata(&source).is_ok_and(|m| m.is_dir());
        if !real || fs::symlink_metadata(&target).is_ok() {
            continue;
        }
        // If git does not ignore it, its content would be committed.
        let path = format!("{}/", name.display());
        if git(to, &["check-ignore", "-q", "--", &path]).is_err() {
            return Ok(format!(
                "{FOLDER} was not copied from the main folder because git does not ignore it."
            ));
        }
        if let Err(e) = clone(&source, &target) {
            return Ok(format!(
                "{FOLDER} could not be copied from the main folder ({e}). {INSTALL}"
            ));
        }
        for cache in CACHES {
            let _ = fs::remove_dir_all(target.join(cache));
        }
        copied = true;
    }
    if !copied {
        return Ok(format!(
            "Packages are not installed: the main folder has no {FOLDER}. {INSTALL}"
        ));
    }
    let root = PathBuf::new();
    let places = folders.iter().chain([&root]);
    let mut locks = places.flat_map(|f| LOCKS.map(|name| f.join(name)));
    let differs = |name: &PathBuf| fs::read(from.join(name)).ok() != fs::read(to.join(name)).ok();
    Ok(match locks.find(differs) {
        Some(name) => format!(
            "{FOLDER} was copied from the main folder, but {} is different there, so some \
packages may be missing or have another version. {INSTALL}",
            name.display()
        ),
        None => format!("{FOLDER} was copied from the main folder, no install needed."),
    })
}

const INSTALL: &str = "Install them only if the task needs it. If the sandbox blocks the \
install, tell the user instead of working around it.";

#[cfg(target_os = "macos")]
fn clone(from: &Path, to: &Path) -> io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let text = |path: &Path| CString::new(path.as_os_str().as_bytes());
    let (from, to) = (text(from)?, text(to)?);
    // One call for the whole folder. Fails, rather than making a full copy, if the disk differs.
    match unsafe { libc::clonefile(from.as_ptr(), to.as_ptr(), 0) } {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(not(target_os = "macos"))]
fn clone(from: &Path, to: &Path) -> io::Result<()> {
    let mut copy = std::process::Command::new("cp");
    let done = copy.args(["-a", "--reflink=always"]).arg(from).arg(to);
    if done.output()?.status.success() {
        return Ok(());
    }
    let _ = fs::remove_dir_all(to);
    Err(io::Error::other("this disk cannot share file contents"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn copies_packages_and_warns_about_other_versions() {
        let dir = crate::tests::temp_dir().canonicalize().unwrap();
        let (main, tree) = (dir.join("mainrepo"), dir.join("work"));
        for place in [&main, &tree] {
            write(place.join("package.json"), "{}");
            write(place.join("web/package.json"), "{}");
            write(place.join("bun.lock"), "1");
            git(place, &["init", "-q"]).unwrap();
            git(place, &["add", "."]).unwrap();
        }
        let packages = tree.join("node_modules");
        assert!(prepare(&main, &tree).unwrap().contains("not installed"));

        write(main.join("node_modules/a/i.js"), "original");
        write(main.join("node_modules/.cache/x"), main.to_str().unwrap());
        write(main.join("web/node_modules/b/i.js"), "b");
        // Without a .gitignore, its content would be committed.
        assert!(prepare(&main, &tree).unwrap().contains("does not ignore"));
        assert!(!packages.exists());

        write(tree.join(".gitignore"), "node_modules\n");
        let note = prepare(&main, &tree).unwrap();
        #[cfg(target_os = "macos")]
        {
            assert!(note.contains("no install needed"), "{note}");
            assert!(tree.join("web/node_modules/b/i.js").exists());
            assert!(!packages.join(".cache").exists());
            assert!(main.join("node_modules/.cache/x").exists());
            // Changing the copy does not change the main folder.
            fs::write(packages.join("a/i.js"), "change").unwrap();
            let source = fs::read_to_string(main.join("node_modules/a/i.js"));
            assert_eq!(source.unwrap(), "original");

            fs::remove_dir_all(&packages).unwrap();
            fs::write(tree.join("bun.lock"), "2").unwrap();
            let note = prepare(&main, &tree).unwrap();
            assert!(note.contains("bun.lock is different"), "{note}");
        }
        #[cfg(not(target_os = "macos"))]
        assert!(!note.is_empty());
    }

    #[test]
    fn other_projects_get_no_note() {
        let dir = crate::tests::temp_dir();
        git(&dir, &["init", "-q"]).unwrap();
        assert_eq!(prepare(&dir, &dir).unwrap(), "");
    }
}
