//! Creating git in a project folder that has none, because workers work in a copy made by git.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::{git, git_with, repo};

/// Never saved in the first commit: possible secrets, and packages that can be installed again.
const SKIP: &str = "\
.env*
!.env*example
!.env*sample
!.env*template
.netrc
.npmrc
.pypirc
*.key
*.pem
*.p12
*.pfx
*.jks
*.keystore
id_rsa*
id_dsa*
id_ecdsa*
id_ed25519*
credentials*.json
service-account*.json
secrets.*
node_modules/
.venv/
__pycache__/
.DS_Store
";

/// Skipped names shown one by one in the question.
const SHOWN: usize = 12;

/// What the first commit will hold.
struct Content {
    files: Vec<String>,
    skipped: Vec<String>,
    /// Folders with their own git. They must be separate projects.
    repos: Vec<String>,
}

/// A folder that is removed again when it is no longer needed.
struct Temp(PathBuf);

impl Temp {
    fn new() -> Result<Self> {
        let dir = std::env::temp_dir().join(format!("mandor-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `Some(true)` if the folder has a git without any commit, `Some(false)` if it has no git of its
/// own, and `None` if workers can already use it.
fn missing(project: &Path) -> Result<Option<bool>> {
    let project = project.canonicalize()?;
    let own = project.join(".git").symlink_metadata().is_ok();
    // The language is fixed, because the error text is compared.
    let find = git_with(
        &project,
        &["rev-parse", "--show-toplevel"],
        &[("LC_ALL", Path::new("C"))],
    );
    let root = match find {
        Ok(text) => PathBuf::from(text.trim_end_matches('\n')).canonicalize()?,
        Err(e) if !own && e.to_string().contains("not a git repository") => {
            return Ok(Some(false));
        }
        Err(e) => return Err(e),
    };
    if root != project {
        let path = project.to_str().context("invalid project folder name")?;
        if !git(&root, &["--literal-pathspecs", "ls-files", "--", path])?.is_empty() {
            return Ok(None);
        }
        if git(&root, &["check-ignore", "-q", "--", path]).is_ok() {
            return Ok(Some(false));
        }
        bail!(
            "git in {} does not have the files of this folder yet, so workers cannot see them. \
Ask the user to commit them there first",
            root.display()
        );
    }
    let empty = git(&project, &["for-each-ref", "--count=1"])?.is_empty()
        && git(&project, &["remote"])?.is_empty();
    if empty && !git(&project, &["ls-files"])?.is_empty() {
        bail!("git in this folder has no commits yet. Ask the user to make the first commit");
    }
    Ok(empty.then_some(true))
}

/// List the files without changing anything in the folder. A folder without git is read through
/// an empty git elsewhere, so that its `.gitignore` files are followed.
fn content(project: &Path, has_git: bool) -> Result<Content> {
    let temp = Temp::new()?;
    let skip = temp.0.join("skip");
    fs::write(&skip, SKIP)?;
    let from = format!("--exclude-from={}", skip.display());
    let mut env = Vec::new();
    let place = temp.0.join("git");
    if !has_git {
        git(&temp.0, &["init", "-q", "--bare", "git"])?;
        env = vec![("GIT_DIR", place.as_path()), ("GIT_WORK_TREE", project)];
    }
    let list = |args: &[&str]| -> Result<Vec<String>> {
        let args = [&["ls-files", "-z", "--others", &from], args].concat();
        let text = git_with(project, &args, &env)?;
        let names = text.split('\0').filter(|n| !n.is_empty());
        Ok(names.map(String::from).collect())
    };
    let all = list(&["--exclude-standard"])?;
    let skipped = list(&["--ignored", "--directory"])?;
    // Checked here too, because the folder's own `.gitignore` may allow a possible secret.
    let exact: HashSet<&String> = skipped.iter().collect();
    let folders: Vec<_> = skipped.iter().filter(|n| n.ends_with('/')).collect();
    let keep = |n: &String| !exact.contains(n) && !folders.iter().any(|f| n.starts_with(*f));
    let kept = all.into_iter().filter(keep);
    let (repos, files) = kept.partition(|name| name.ends_with('/'));
    Ok(Content {
        files,
        skipped,
        repos,
    })
}

fn size(bytes: u64) -> String {
    match bytes / (1024 * 1024) {
        0 => "less than 1 MB".into(),
        mb => format!("{mb} MB"),
    }
}

fn names(title: &str, names: &[String]) -> String {
    if names.is_empty() {
        return String::new();
    }
    let mut text = format!("\n\n{title}");
    for name in names.iter().take(SHOWN) {
        text += &format!("\n  {name}");
    }
    if names.len() > SHOWN {
        text += &format!("\n  and {} more", names.len() - SHOWN);
    }
    text
}

/// The question for the user, or `None` if workers can already use this folder.
pub fn question(project: &Path) -> Result<Option<String>> {
    let Some(has_git) = missing(project)? else {
        return Ok(None);
    };
    let found = content(project, has_git)?;
    let meta = |name: &String| project.join(name).symlink_metadata();
    let bytes = found.files.iter().filter_map(|n| Some(meta(n).ok()?.len()));
    let (problem, ask) = match has_git {
        true => (
            "The git in this folder is still empty",
            "Make its first commit",
        ),
        false => ("This folder has no git", "Create git here"),
    };
    let mut text = format!(
        "{problem}, so workers cannot use it.\n\n{ask}? {} ({}) will be saved in the first \
commit.\nOnly on this laptop: nothing is uploaded, and your files do not change.",
        match found.files.len() {
            1 => "1 file".into(),
            n => format!("{n} files"),
        },
        size(bytes.sum()),
    );
    text += &names(
        "!! Not saved, because they may hold secrets or can be made again:",
        &found.skipped,
    );
    text += &names(
        "!! Not saved, because they have their own git:",
        &found.repos,
    );
    Ok(Some(text))
}

/// Create git and the first commit. Does nothing if that already happened.
pub fn create(project: &Path) -> Result<()> {
    let Some(has_git) = missing(project)? else {
        return Ok(());
    };
    let found = content(project, has_git)?;
    if !has_git {
        git(project, &["init", "-q", "-b", "main"])?;
    }
    let result = first_commit(project, &found);
    if result.is_err() && !has_git {
        // Made just above, so nothing of the user is in it.
        let _ = fs::remove_dir_all(project.join(".git"));
    }
    result
}

fn first_commit(project: &Path, found: &Content) -> Result<()> {
    let folder = repo(project)?.git;
    // Kept inside `.git`, so that the user's own `.gitignore` does not change.
    let exclude = folder.join("info/exclude");
    fs::create_dir_all(folder.join("info"))?;
    let mut rules = fs::read_to_string(&exclude).unwrap_or_default();
    rules += "\n# Added by Mandor: possible secrets, packages, and folders with their own git.\n";
    rules += SKIP;
    for name in &found.repos {
        rules.push('/');
        for c in name.chars() {
            if "\\*?[]".contains(c) {
                rules.push('\\');
            }
            rules.push(c);
        }
        rules.push('\n');
    }
    fs::write(&exclude, rules)?;
    if !found.files.is_empty() {
        // Exactly the listed files, whatever `.gitignore` says about the skipped ones.
        let temp = Temp::new()?;
        let list = temp.0.join("files");
        fs::write(&list, found.files.join("\0"))?;
        let from = format!("--pathspec-from-file={}", list.display());
        let add = ["--literal-pathspecs", "add", &from, "--pathspec-file-nul"];
        git(project, &add)?;
    }
    let commit = ["commit", "-q", "--allow-empty", "--no-gpg-sign", "-m"];
    git(project, &[&commit[..], &["Initial commit"]].concat())?;
    Ok(())
}
