//! An encrypted home for Mandor on a shared computer (Linux). While it is open, `HOME` is inside
//! it, so that logins, projects, and everything Mandor saves stay together.

mod lock;
mod setup;

use std::ffi::CStr;
use std::fs::{self, File, TryLockError};
use std::io::{IsTerminal, stdin};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

pub use self::lock::{Idle, LOCK, LOCK_UNUSED, close, close_later};
pub use self::setup::run as setup;

const HELPER: &str = "/usr/local/sbin/mandor-vault";
/// The home outside the vault. Only set while Mandor runs in the vault.
pub const OUTSIDE: &str = "MANDOR_VAULT";

struct Vault {
    /// The normal home.
    home: PathBuf,
    dir: PathBuf,
}

impl Vault {
    /// `None` if this user has no vault.
    fn find() -> Option<Self> {
        if !cfg!(target_os = "linux") {
            return None;
        }
        let (user, home) = account()?;
        let image = Path::new("/var/lib/mandor-vault").join(format!("{user}.img"));
        let dir = Path::new("/vault").join(user);
        image.exists().then_some(Self { home, dir })
    }

    fn mounted(&self) -> bool {
        let mounts = fs::read_to_string("/proc/self/mounts").unwrap_or_default();
        is_mounted(&mounts, &self.dir)
    }

    /// Opening and locking never happen at the same time.
    fn guard(&self) -> Result<File> {
        let file = File::create(self.home.join(".mandor-vault.lock"))?;
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::Error(e)) => return Err(e.into()),
                Err(_) if Instant::now() > deadline => {
                    bail!("the vault is being opened or locked in another terminal")
                }
                Err(_) => sleep(Duration::from_millis(50)),
            }
        }
    }
}

fn is_mounted(mounts: &str, dir: &Path) -> bool {
    let mut places = mounts.lines().filter_map(|l| l.split(' ').nth(1));
    places.any(|place| Path::new(place) == dir)
}

/// Name and home from the system, because `HOME` can be inside the vault.
fn account() -> Option<(String, PathBuf)> {
    unsafe {
        let user = libc::getpwuid(libc::getuid());
        let text = |field| CStr::from_ptr(field).to_str().ok().map(String::from);
        (!user.is_null()).then_some(())?;
        Some((text((*user).pw_name)?, text((*user).pw_dir)?.into()))
    }
}

/// Mandor's data folder, also while the vault is locked.
pub fn base() -> Result<PathBuf> {
    if let Some(base) = std::env::var_os("MANDOR_HOME") {
        return Ok(base.into());
    }
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    let home = Vault::find().map(|vault| vault.dir).or_else(home);
    Ok(home.context("HOME is not set")?.join(".mandor"))
}

/// This user has a vault, open or not.
#[cfg(target_os = "linux")]
pub fn exists() -> bool {
    Vault::find().is_some()
}

/// Mandor runs in the vault, so it is locked again when Mandor ends.
pub fn inside() -> bool {
    std::env::var_os(OUTSIDE).is_some()
}

/// Ask for the password if needed, and move this process into the vault. Keep the result until
/// Mandor is running: until then the vault is not locked.
pub fn enter() -> Result<Option<File>> {
    let vault = match Vault::find() {
        Some(vault) if !inside() => vault,
        _ => return Ok(None),
    };
    let guard = vault.guard()?;
    let locked = !vault.mounted();
    if locked {
        if !stdin().is_terminal() {
            bail!("the vault is locked, open Mandor in a terminal");
        }
        println!("The vault is locked.");
        // The password goes straight to cryptsetup. Mandor never sees it.
        helper("open")?;
    }
    prepare(&vault, locked)?;
    // Nothing else runs in this process yet.
    unsafe {
        std::env::set_var(OUTSIDE, &vault.home);
        std::env::set_var("HOME", &vault.dir);
        // Claude Code keeps the output of commands there.
        std::env::set_var("TMPDIR", vault.dir.join(".tmp"));
        std::env::set_var("CLAUDE_CODE_TMPDIR", vault.dir.join(".tmp"));
    }
    std::env::set_current_dir(&vault.dir)?;
    Ok(Some(guard))
}

/// The user's shell settings still apply inside the vault.
/// `opened`: just now, so nothing runs in it yet.
fn prepare(vault: &Vault, opened: bool) -> Result<()> {
    let temp = vault.dir.join(".tmp");
    if opened {
        // Left over from the last time.
        let _ = fs::remove_dir_all(&temp);
    }
    fs::create_dir_all(&temp)?;
    for name in [".profile", ".bashrc"] {
        let file = vault.dir.join(name);
        if !file.exists() {
            fs::write(file, shell_settings(&vault.home, name))?;
        }
    }
    Ok(())
}

fn shell_settings(home: &Path, name: &str) -> String {
    let home = home.to_string_lossy().replace('\'', r"'\''");
    format!(
        "# Made by Mandor: use the settings from outside the vault.\n\
         vault=$HOME\nHOME='{home}'\n[ -f ~/{name} ] && . ~/{name}\nHOME=$vault\nunset vault\n"
    )
}

fn helper(action: &str) -> Result<()> {
    let done = Command::new("sudo").args(["-n", HELPER, action]).status();
    if !done.context("cannot run sudo")?.success() {
        bail!("the vault could not do this: {action}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_an_open_vault() {
        let mounts = "/dev/sdd / ext4 rw 0 0\n/dev/mapper/v /vault/ana ext4 rw 0 0\n";
        assert!(is_mounted(mounts, Path::new("/vault/ana")));
        assert!(!is_mounted(mounts, Path::new("/vault/an")));
    }

    #[test]
    fn shell_settings_come_from_outside() {
        let base = crate::tests::temp_dir();
        let (home, vault) = (base.join("it's"), base.join("vault"));
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&vault).unwrap();
        fs::write(home.join(".profile"), "TOOLS=$HOME/bin\n").unwrap();
        let settings = shell_settings(&home, ".profile");
        fs::write(vault.join(".profile"), settings).unwrap();
        let script = ". ~/.profile; printf '%s|%s' \"$TOOLS\" \"$HOME\"";
        let mut sh = Command::new("/bin/sh");
        let out = sh
            .args(["-c", script])
            .env("HOME", &vault)
            .output()
            .unwrap();
        let want = format!("{}/bin|{}", home.display(), vault.display());
        assert_eq!(String::from_utf8_lossy(&out.stdout), want);
    }
}
