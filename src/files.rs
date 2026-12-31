//! Git changes, file tree, and file contents. Read-only, and all from the laptop.

mod code;
mod doc;
mod grep;
pub mod history;
mod outside;
mod panel;
pub mod save;
mod timer;
mod tree;
mod viewer;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

pub use self::doc::{Doc, Draft};
pub use self::grep::{Hit, grep};
pub use self::history::History;
pub use self::outside::{open_here, open_outside, opens_outside};
pub use self::panel::{Buttons, Click, Hits, Page, Tab, draw, tabs};
pub use self::timer::Timer;
pub use self::tree::Tree;
pub use self::viewer::{Button, Mode, Viewer};
use crate::gitops::{self, Doing};
use crate::worker::git_with;

/// Files larger than this are not shown.
const MAX_BYTES: u64 = 1024 * 1024;

/// The folder being viewed, and its base branch to compare with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Place {
    pub dir: PathBuf,
    /// Full git name. Empty means comparing with the last commit.
    pub base: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub path: String,
    /// The letter from git: M, A, D, or `?` for files unknown to git.
    pub kind: char,
    /// Lines added and removed. Empty for binary files.
    pub lines: Option<(usize, usize)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub branch: String,
    /// Commits not pushed and not pulled yet. Empty if it is not on the remote yet.
    pub apart: Option<(usize, usize)>,
    /// Commits since the base branch, if there is one.
    pub commits: Option<usize>,
    /// A merge or similar that is not finished.
    pub doing: Option<Doing>,
    pub changes: Vec<Change>,
}

/// A worker may be using git, so its lock must not be taken.
fn git(dir: &Path, args: &[&str]) -> Result<String> {
    git_with(dir, args, &[("GIT_OPTIONAL_LOCKS", Path::new("0"))])
}

/// The commit where this branch started to differ from its base.
fn start(place: &Place) -> String {
    let base = place.base.as_ref();
    let found = base.and_then(|base| git(&place.dir, &["merge-base", "HEAD", base]).ok());
    found.map_or("HEAD".into(), |id| id.trim().to_string())
}

fn names(text: &str) -> impl Iterator<Item = &str> {
    text.split('\0').filter(|n| !n.is_empty())
}

const DIFF: [&str; 5] = [
    "diff",
    "--no-ext-diff",
    "--no-textconv",
    "--no-color",
    "--no-renames",
];

/// Everything that differs from the base branch, including uncommitted changes.
pub fn status(place: &Place) -> Result<Status> {
    let dir = &place.dir;
    let start = start(place);
    let kinds = git(dir, &[&DIFF[..], &["--name-status", "-z", &start]].concat())?;
    let kinds: Vec<_> = names(&kinds).collect();
    let counts = git(dir, &[&DIFF[..], &["--numstat", "-z", &start]].concat())?;
    let mut lines = BTreeMap::new();
    for row in names(&counts) {
        let mut parts = row.splitn(3, '\t');
        let mut next = || parts.next().unwrap_or_default();
        let (added, removed, path) = (next().parse(), next().parse(), next());
        lines.insert(path, added.ok().zip(removed.ok()));
    }
    let mut changes: Vec<_> = kinds
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| Change {
            path: pair[1].into(),
            kind: pair[0].chars().next().unwrap_or('M'),
            lines: lines.get(pair[1]).copied().flatten(),
        })
        .collect();
    let new = git(dir, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    changes.extend(names(&new).map(|path| Change {
        path: path.into(),
        kind: '?',
        lines: read(dir, path).ok().map(|text| (text.lines().count(), 0)),
    }));
    // Git lists conflicting files twice.
    changes.sort_by_key(|c| (c.path.clone(), c.kind != 'U'));
    changes.dedup_by(|a, b| a.path == b.path);
    let branch = git(dir, &["branch", "--show-current"])?;
    let apart = ["rev-list", "--left-right", "--count", "HEAD...@{u}"];
    let apart = git(dir, &apart).ok().and_then(|text| {
        let (ahead, behind) = text.trim().split_once('\t')?;
        Some((ahead.parse().ok()?, behind.parse().ok()?))
    });
    let commits = place.base.as_ref().and_then(|_| {
        let range = format!("{start}..HEAD");
        let count = git(dir, &["rev-list", "--count", &range]).ok()?;
        count.trim().parse().ok()
    });
    let folder = git(dir, &["rev-parse", "--absolute-git-dir"])?;
    Ok(Status {
        branch: branch.trim().into(),
        apart,
        commits,
        doing: gitops::doing(folder.trim().as_ref()),
        changes,
    })
}

/// Images and PDFs in these folders are listed even if git ignores them, because agents save
/// screenshots there.
const SHOTS: [&str; 2] = ["screenshots", "backup"];

/// All files except those ignored by git, such as `node_modules` and `.env`.
pub fn list(place: &Place) -> Result<Vec<String>> {
    let all = [
        "ls-files",
        "--cached",
        "--others",
        "--exclude-standard",
        "-z",
    ];
    let all = git(&place.dir, &all)?;
    let gone = git(&place.dir, &["ls-files", "--deleted", "-z"])?;
    let gone: BTreeSet<_> = names(&gone).collect();
    let shots = git(
        &place.dir,
        &[&["ls-files", "--others", "-z", "--"], &SHOTS[..]].concat(),
    )?;
    let shots = names(&shots).filter(|name| opens_outside(name, false));
    let all = names(&all).filter(|n| !gone.contains(n));
    let all: BTreeSet<_> = all.chain(shots).collect();
    Ok(all.into_iter().map(String::from).collect())
}

/// File content. Symlinks out of the folder and pipes are refused, because a worker can create them.
pub fn read(dir: &Path, path: &str) -> Result<String> {
    Ok(String::from_utf8_lossy(&read_bytes(dir, path)?).into())
}

/// The real path of a file in this folder.
pub fn regular(dir: &Path, path: &str) -> Result<PathBuf> {
    let dir = dir.canonicalize()?;
    let file = dir.join(path).canonicalize();
    let file = file.context("this file no longer exists")?;
    if !file.starts_with(&dir) {
        bail!("this file is a link to outside the project");
    }
    if !file.is_file() {
        bail!("this is not a regular file");
    }
    Ok(file)
}

pub fn read_bytes(dir: &Path, path: &str) -> Result<Vec<u8>> {
    let file = regular(dir, path)?;
    let info = fs::metadata(&file)?;
    if info.len() > MAX_BYTES {
        bail!("this file is too large to show: {} KB", info.len() / 1024);
    }
    let bytes = fs::read(&file)?;
    if bytes.contains(&0) {
        bail!("this is a binary file");
    }
    Ok(bytes)
}

/// Diff text from git. A new file is written as all added lines.
pub fn diff(place: &Place, path: &str) -> Result<String> {
    let known = format!(":(literal){path}");
    let (dir, start) = (&place.dir, start(place));
    let text = git(dir, &[&DIFF[..], &[&start, "--", &known]].concat())?;
    let new = ["ls-files", "--others", "--exclude-standard", "--", &known];
    if !text.is_empty() || git(dir, &new)?.is_empty() {
        return Ok(text);
    }
    let body = read(dir, path)?;
    let count = body.lines().count();
    let lines: String = body.lines().map(|l| format!("+{l}\n")).collect();
    Ok(format!("@@ -0,0 +1,{count} @@\n{lines}"))
}

/// Message and all changes of one commit. A merge commit is compared with its first parent.
pub fn commit(dir: &Path, id: &str) -> Result<String> {
    let format = "--format=%H%n%an, %ad%+D%n%n%B";
    let head = [
        "show",
        "--no-show-signature",
        "-m",
        "--first-parent",
        format,
    ];
    let args = [&head[..], &DIFF[1..], &["--patch", id, "--"]].concat();
    let mut text = git(dir, &args)?;
    if text.len() > MAX_BYTES as usize {
        let end = (0..=MAX_BYTES as usize)
            .rev()
            .find(|i| text.is_char_boundary(*i));
        text.truncate(end.unwrap_or(0));
        text += "\n\n... this commit is too large, the rest is not shown";
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_with_the_base_branch() {
        let dir = crate::tests::temp_dir().canonicalize().unwrap();
        let run = |args: &[&str]| {
            let user = [
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.invalid",
            ];
            crate::worker::git(&dir, &[&user[..], args].concat()).unwrap()
        };
        run(&["init", "-q", "-b", "dev"]);
        fs::write(dir.join(".gitignore"), "secret\nscreenshots\nbackup\n").unwrap();
        fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        fs::write(dir.join("remove.txt"), "x\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-qm", "first"]);
        run(&["checkout", "-qb", "feature"]);
        fs::write(dir.join("a.txt"), "one\nthree\n").unwrap();
        run(&["commit", "-qam", "change"]);
        fs::remove_file(dir.join("remove.txt")).unwrap();
        fs::write(dir.join("new [1].txt"), "b\nc\n").unwrap();
        fs::write(dir.join("secret"), "x").unwrap();
        fs::create_dir(dir.join("screenshots")).unwrap();
        fs::create_dir_all(dir.join("backup/topic")).unwrap();
        for name in ["screenshots/a.png", "backup/topic/b.png", "backup/notes"] {
            fs::write(dir.join(name), "x").unwrap();
        }

        let mut place = Place {
            dir: dir.clone(),
            base: Some("refs/heads/dev".into()),
        };
        let seen = |place: &Place| -> Vec<_> {
            let found = status(place).unwrap();
            assert_eq!(found.branch, "feature");
            assert_eq!(found.commits, place.base.as_ref().map(|_| 1));
            let all = found.changes.into_iter();
            all.map(|c| (c.kind, c.path, c.lines)).collect()
        };
        let new = ('?', "new [1].txt".to_string(), Some((2, 0)));
        let gone = ('D', "remove.txt".to_string(), Some((0, 1)));
        let changed = ('M', "a.txt".to_string(), Some((1, 1)));
        assert_eq!(seen(&place), [changed, new.clone(), gone.clone()]);
        assert!(diff(&place, "a.txt").unwrap().contains("-two\n+three"));
        assert!(diff(&place, "new [1].txt").unwrap().ends_with("+b\n+c\n"));
        assert!(diff(&place, "remove.txt").unwrap().contains("-x"));
        // Without a base branch, only uncommitted changes.
        place.base = None;
        assert_eq!(seen(&place), [new, gone]);
        assert_eq!(diff(&place, "a.txt").unwrap(), "");
        assert_eq!(
            list(&place).unwrap(),
            [
                ".gitignore",
                "a.txt",
                "backup/topic/b.png",
                "new [1].txt",
                "screenshots/a.png"
            ]
        );
    }

    #[test]
    fn refuses_files_outside_the_folder() {
        let dir = crate::tests::temp_dir();
        fs::create_dir_all(dir.join("p")).unwrap();
        fs::write(dir.join("outside"), "secret").unwrap();
        fs::write(dir.join("p/binary"), [0, 1]).unwrap();
        std::os::unix::fs::symlink(dir.join("outside"), dir.join("p/link")).unwrap();
        let error = |path: &str| read(&dir.join("p"), path).unwrap_err().to_string();
        assert!(error("link").contains("outside the project"));
        assert!(error("../outside").contains("outside the project"));
        assert!(error("binary").contains("binary"));
        assert!(error("not-present").contains("no longer exists"));
    }
}
