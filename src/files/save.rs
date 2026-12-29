//! Writing files. Never overwrites changes the user has not seen.

use std::fs::{self, OpenOptions};
use std::hash::{DefaultHasher, Hasher};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};

use super::Place;

/// Marker of a file's content.
pub fn hash(bytes: &[u8]) -> u64 {
    let mut hash = DefaultHasher::new();
    hash.write(bytes);
    hash.finish()
}

/// Its real location, which must stay inside `dir`: a worker can create symlinks.
fn target(dir: &Path, path: &str) -> Result<PathBuf> {
    let file = dir.join(path);
    let real = match file.canonicalize() {
        Ok(real) => real,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let parent = file.parent().context("this file has no folder")?;
            fs::create_dir_all(parent)?;
            let name = file.file_name().context("this file has no name")?;
            parent.canonicalize()?.join(name)
        }
        Err(e) => return Err(e.into()),
    };
    if !real.starts_with(dir.canonicalize()?) {
        bail!("this file is a link to outside the project");
    }
    Ok(real)
}

/// `base`: the content that may be overwritten. `None` means the user agreed to overwrite anything.
/// Returns `false` without writing if the content is different.
pub fn save(place: &Place, path: &str, text: &str, base: Option<u64>) -> Result<bool> {
    if let Some(base) = base {
        match fs::read(place.dir.join(path)) {
            Ok(bytes) if hash(&bytes) == base => {}
            Ok(_) => return Ok(false),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e).context("cannot read the file on disk"),
        }
    }
    let file = target(&place.dir, path)?;
    // Written in place, so that its permissions and links stay.
    let mut out = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&file)
        .context("cannot save this file")?;
    out.write_all(text.as_bytes())?;
    Ok(true)
}

/// Location of a new file from what the user typed: in the session folder, `~/...`, or a full path.
pub fn locate(place: &Place, home: &Path, typed: &str) -> Result<(Place, String)> {
    let typed = typed.trim();
    if typed.is_empty() || typed.ends_with('/') {
        bail!("type a file name");
    }
    let path = match typed.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => place.dir.join(typed),
    };
    if path.components().any(|c| c == Component::ParentDir) {
        bail!("use a full path instead of \"..\"");
    }
    if let Ok(inside) = path.strip_prefix(&place.dir) {
        return Ok((place.clone(), inside.to_string_lossy().into()));
    }
    let (dir, name) = path
        .parent()
        .zip(path.file_name())
        .context("no file name")?;
    let dir = Place {
        dir: dir.into(),
        base: None,
    };
    Ok((dir, name.to_string_lossy().into()))
}

/// A new file. Refused if the name is already taken.
pub fn create(place: &Place, path: &str, text: &str) -> Result<()> {
    fs::create_dir_all(&place.dir)?;
    let file = target(&place.dir, path)?;
    let made = OpenOptions::new().write(true).create_new(true).open(&file);
    let mut out = match made {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            bail!("this name is already used")
        }
        made => made.context("cannot create this file")?,
    };
    out.write_all(text.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_what_the_user_has_not_seen() {
        let home = crate::tests::temp_dir().canonicalize().unwrap();
        let place = Place {
            dir: home.join("shop"),
            base: None,
        };
        create(&place, "notes/a.md", "one").unwrap();
        assert!(create(&place, "notes/a.md", "x").is_err());
        let file = place.dir.join("notes/a.md");
        assert!(save(&place, "notes/a.md", "two", Some(hash(b"one"))).unwrap());
        assert!(!save(&place, "notes/a.md", "three", Some(hash(b"one"))).unwrap());
        assert_eq!(fs::read_to_string(&file).unwrap(), "two");
        fs::remove_file(&file).unwrap();
        assert!(!save(&place, "notes/a.md", "three", Some(hash(b"two"))).unwrap());
        assert!(save(&place, "notes/a.md", "three", None).unwrap());

        // Symlinks out of the folder are not followed.
        fs::write(home.join("outside"), "original").unwrap();
        for (name, to) in [("present", "outside"), ("not-yet", "empty")] {
            std::os::unix::fs::symlink(home.join(to), place.dir.join(name)).unwrap();
            assert!(save(&place, name, "x", None).is_err());
            assert!(create(&place, name, "x").is_err());
        }
        assert_eq!(
            fs::read_to_string(home.join("outside")).unwrap(),
            "original"
        );
        assert!(!home.join("empty").exists());
    }

    #[test]
    fn finds_where_to_save() {
        let place = Place {
            dir: "/p/shop".into(),
            base: Some("x".into()),
        };
        let at = |typed| {
            let (place, path) = locate(&place, Path::new("/h"), typed).unwrap();
            (place.dir.display().to_string(), path)
        };
        assert_eq!(at(" a/b.md "), ("/p/shop".into(), "a/b.md".into()));
        assert_eq!(at("/p/shop/c"), ("/p/shop".into(), "c".into()));
        assert_eq!(at("~/n/d.md"), ("/h/n".into(), "d.md".into()));
        for bad in ["", "  ", "a/", "../x"] {
            assert!(locate(&place, Path::new("/h"), bad).is_err());
        }
    }
}
