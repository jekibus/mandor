//! Images and PDFs open in their own Mac app, because a terminal cannot show them. From Linux they
//! open on the Mac that shows this Mandor.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::remote::picture;

/// Nothing that can run something, because `open` would start it and workers can create files.
const KINDS: [&str; 14] = [
    "png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "avif", "bmp", "tif", "tiff", "ico",
    "svg", "pdf",
];

fn kind(path: &Path) -> String {
    let kind = path.extension().unwrap_or_default();
    kind.to_string_lossy().to_lowercase()
}

/// `diff`: the changes are wanted. An SVG is text, so it has some to show.
pub fn opens_outside(path: &str, diff: bool) -> bool {
    let kind = kind(path.as_ref());
    KINDS.contains(&kind.as_str()) && !(diff && kind == "svg")
}

fn known(file: &Path) -> Result<String> {
    let kind = kind(file);
    if !KINDS.contains(&kind.as_str()) {
        bail!("this is a link to another kind of file");
    }
    Ok(kind)
}

/// `file` is the real file, with links already followed.
pub fn open_outside(file: &Path) -> Result<()> {
    known(file)?;
    if cfg!(target_os = "macos") {
        open_here(file)
    } else {
        picture::offer(file)
    }
}

pub fn open_here(file: &Path) -> Result<()> {
    let kind = known(file)?;
    if !cfg!(target_os = "macos") {
        bail!("images and PDFs can only be opened on a Mac");
    }
    let mut open = Command::new("/usr/bin/open");
    if kind == "svg" {
        // Often opened by a browser otherwise, which runs the scripts in it.
        open.args(["-a", "Preview"]);
    }
    let out = open.arg(file).output().context("cannot run open")?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_images_and_pdfs_open_outside() {
        let full = |path| opens_outside(path, false);
        assert!(full("a/Photo.PNG") && full("b.pdf") && full("c.svg"));
        assert!(!full("a.rs") && !full("run.command") && !full("x.app") && !full("png"));
        assert!(opens_outside("a.png", true) && !opens_outside("c.svg", true));
        // A link named like an image, to something that would run.
        let error = open_outside("/tmp/run.command".as_ref()).unwrap_err();
        assert!(error.to_string().contains("another kind"));
    }
}
