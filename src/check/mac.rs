//! The sandbox of macOS.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::Result;

const RULES: &str = include_str!("mac.sb");
pub const NEEDS: &str = "cannot run the check with sandbox-exec";

pub struct Cage;

/// Logins are in the Keychain, which the rules keep closed.
pub fn command(
    worktree: &Path,
    temp: &Path,
    command: &str,
    _hidden: &[PathBuf],
) -> Result<(Command, Cage)> {
    let param = |name: &str, path: &Path| format!("{name}={}", path.display());
    let mut cmd = Command::new("/usr/bin/sandbox-exec");
    cmd.args(["-D", &param("WORKTREE", worktree)])
        .args(["-D", &param("TEMP", temp)])
        .args(["-p", RULES, "/bin/sh", "-c", command]);
    Ok((cmd, Cage))
}
