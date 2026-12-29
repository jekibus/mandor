//! Unsaved text, one file per session in `~/.mandor/drafts`.

use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::files::Draft;

/// `key` is "leader <name>" or "worker <id>".
fn file(base: &Path, key: &str) -> PathBuf {
    let name = key.replace([' ', '/'], "-");
    base.join("drafts").join(format!("{name}.json"))
}

pub fn load(base: &Path, key: &str) -> Result<Vec<Draft>> {
    let file = file(base, key);
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).context("cannot read the unsaved files"),
    };
    match serde_json::from_slice(&bytes) {
        Ok(drafts) => Ok(drafts),
        Err(_) => {
            // Set aside, so that the next draft does not overwrite it.
            let aside = file.with_extension("damaged");
            fs::rename(&file, &aside)?;
            bail!("unsaved files are damaged, moved to {}", aside.display());
        }
    }
}

pub fn store(base: &Path, key: &str, drafts: &[Draft]) -> Result<()> {
    if drafts.is_empty() {
        return forget(base, key);
    }
    let file = file(base, key);
    let dir = file.parent().context("no folder for unsaved files")?;
    // It may contain private notes.
    let mut folder = DirBuilder::new();
    folder.recursive(true).mode(0o700).create(dir)?;
    let temp = file.with_extension("tmp");
    let mut open = OpenOptions::new();
    let open = open.write(true).create(true).truncate(true).mode(0o600);
    open.open(&temp)?.write_all(&serde_json::to_vec(drafts)?)?;
    fs::rename(&temp, &file).context("cannot keep the unsaved files")
}

pub fn forget(base: &Path, key: &str) -> Result<()> {
    match fs::remove_file(file(base, key)) {
        Err(e) if e.kind() != ErrorKind::NotFound => {
            Err(e).context("cannot delete the unsaved files")
        }
        _ => Ok(()),
    }
}
