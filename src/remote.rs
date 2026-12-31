//! Mandor on another computer, over SSH. It runs there by itself; this only shows it in a terminal
//! here, next to the local one.

mod answer;
pub mod bridge;
pub mod news;
pub mod picture;
pub mod popup;

use std::fs;
use std::io::stdout;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use crossterm::cursor::MoveTo;
use crossterm::execute;
use serde::{Deserialize, Serialize};

use crate::terminal;

/// Set for the Mandor on the other side, so that it knows how the user opened it.
pub const REMOTE: &str = "MANDOR_REMOTE";
const INSTALL: &str =
    "curl -fsSL https://raw.githubusercontent.com/jekibus/mandor/main/install.sh | sh";
/// SSH itself failed, or the connection was lost.
const LOST: i32 = 255;
/// Room for the last lines from Windows, such as wrong passwords and an error.
const LAST_LINES: u16 = 8;
/// Mandor is shown by then, so its end takes one line.
const STARTED: Duration = Duration::from_secs(45);
const RETRY: Duration = Duration::from_secs(5);
/// Terminal apps that run a `.command` file in a new window.
const WINDOWS: [&str; 3] = [
    "com.apple.Terminal",
    "com.googlecode.iterm2",
    "com.mitchellh.ghostty",
];

/// Kept in its own file, because the terminal command changes it while Mandor runs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Remote {
    /// As for `ssh`: `user@computer`, or a name from `~/.ssh/config`.
    pub address: String,
    /// Mandor is in WSL on a Windows computer. Unknown until the first connection.
    windows: Option<bool>,
    /// Sites it may open through this computer, as `host:port`.
    #[serde(default)]
    pub sites: Vec<String>,
    #[serde(default)]
    pub share: bool,
}

fn file(base: &Path) -> PathBuf {
    base.join("remote.json")
}

impl Remote {
    pub fn load(base: &Path) -> Self {
        let text = fs::read_to_string(file(base)).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn save(&self, base: &Path) -> Result<()> {
        fs::create_dir_all(base)?;
        Ok(fs::write(file(base), serde_json::to_vec_pretty(self)?)?)
    }

    /// Keep another address. What was known about the old computer is forgotten.
    pub fn set(base: &Path, address: &str) -> Result<Self> {
        let address = address.trim();
        let odd = |c: char| c.is_whitespace() || c.is_control();
        // With a dash it would be an option of ssh.
        if address.is_empty() || address.starts_with('-') || address.contains(odd) {
            bail!("type an SSH address, for example ana@192.168.1.20");
        }
        let old = Self::load(base);
        if old.address == address {
            return Ok(old);
        }
        let new = Self {
            address: address.into(),
            ..Self::default()
        };
        new.save(base)?;
        Ok(new)
    }

    /// Let it open these sites through this computer, or stop that. A running `mandor remote`
    /// notices the change.
    pub fn share(base: &Path, sites: &str, on: bool) -> Result<Self> {
        let sites = bridge::parse(sites)?;
        if on && sites.is_empty() {
            bail!("which site? For example 192.168.1.5:8000");
        }
        let mut remote = Self::load(base);
        if remote.address.is_empty() {
            bail!("first set up the other computer: mandor remote <user>@<computer>");
        }
        (remote.sites, remote.share) = (sites, on);
        remote.save(base)?;
        Ok(remote)
    }

    /// Share these too. If sharing was off, the sites of that time do not come back.
    fn add(base: &Path, sites: &str) -> Result<Self> {
        let old = Self::load(base);
        let sites = bridge::parse(sites)?;
        if sites.is_empty() || !old.share {
            return Self::share(base, &sites.join(" "), true);
        }
        Self::share(base, &[old.sites, sites].concat().join(" "), true)
    }

    /// Stop sharing these, or all if none are named.
    fn unshare(base: &Path, sites: &str) -> Result<Self> {
        let old = Self::load(base);
        let stop = bridge::parse(sites)?;
        if let Some(other) = stop.iter().find(|s| !old.sites.contains(s)) {
            bail!("{other} is not shared");
        }
        let left: Vec<_> = old.sites.iter().filter(|s| !stop.contains(s)).collect();
        if stop.is_empty() || left.is_empty() {
            return Self::share(base, &old.sites.join(" "), false);
        }
        let left: Vec<_> = left.into_iter().map(String::as_str).collect();
        Self::share(base, &left.join(" "), old.share)
    }

    fn ssh(&self) -> Command {
        let mut ssh = Command::new("ssh");
        // Notice a lost connection, for example after sleep, in about 15 seconds.
        for option in [
            "ConnectTimeout=10",
            "ServerAliveInterval=5",
            "ServerAliveCountMax=3",
            "LogLevel=ERROR",
        ] {
            ssh.args(["-o", option]);
        }
        ssh
    }

    /// Find out which kind of computer it is, once.
    fn know(&mut self, base: &Path, ask: bool) -> Result<()> {
        if self.windows.is_some() {
            return Ok(());
        }
        let mut ssh = self.ssh();
        if !ask {
            ssh.args(["-o", "BatchMode=yes"]).stdin(Stdio::null());
        }
        // Only a Windows shell replaces one of the two.
        ssh.args(["--", &self.address, "echo %OS%$env:OS"]);
        // Errors and questions of ssh go to the terminal, if there is one.
        ssh.stderr(if ask {
            Stdio::inherit()
        } else {
            Stdio::piped()
        });
        let out = ssh.output().context("cannot run ssh")?;
        if !out.status.success() {
            let why = String::from_utf8_lossy(&out.stderr);
            bail!("cannot connect to {}. {}", self.address, why.trim());
        }
        self.windows = Some(String::from_utf8_lossy(&out.stdout).contains("Windows_NT"));
        let mut ssh = self.ssh();
        ssh.args(["--", &self.address, &self.command("mandor --version")]);
        let out = ssh.stdin(Stdio::null()).output()?;
        if !out.status.success() {
            bail!("Mandor does not run there yet. Install it there with:\n{INSTALL}");
        }
        self.save(base)
    }

    /// Through a login shell, because `mandor` and `claude` are often only in its `PATH`.
    fn command(&self, mandor: &str) -> String {
        let run = format!("env {REMOTE}=1 bash -lc \"{mandor}\"");
        match self.windows {
            Some(true) => format!("wsl --cd ~ {run}"),
            _ => run,
        }
    }
}

/// `mandor remote [address]`: show it in this terminal, and connect again when the connection is
/// lost. Returns the exit code.
pub fn open(base: &Path, address: Option<&str>) -> Result<i32> {
    let mut remote = match address {
        Some(address) => Remote::set(base, address)?,
        None => Remote::load(base),
    };
    if remote.address.is_empty() {
        bail!("which computer? The first time: mandor remote <user>@<computer>");
    }
    remote.know(base, true)?;
    // The first connection may have asked for something. This one must not.
    let quiet = remote.clone();
    let run = move |what: &str| {
        let mut ssh = quiet.ssh();
        ssh.args(["-o", "BatchMode=yes", "--", &quiet.address]);
        ssh.arg(quiet.command(&format!("mandor {what}")));
        ssh
    };
    let back = news::follow(base.to_path_buf(), run.clone());
    let (home, address) = (base.to_path_buf(), remote.address.clone());
    let shared = move || {
        let now = Remote::load(&home);
        let on = now.share && now.address == address;
        if on { now.sites } else { Vec::new() }
    };
    bridge::follow(shared, move |sites| back.share(sites), run);
    picture::keep_clean(base.to_path_buf());
    loop {
        let mut ssh = remote.ssh();
        ssh.args(["-t", "--", &remote.address, &remote.command("mandor")]);
        let since = Instant::now();
        let code = ssh.status().context("cannot run ssh")?.code();
        // The other side cannot always clean up this terminal, for example when it was switched off.
        terminal::restore(true);
        match code {
            Some(LOST) => {}
            code => {
                if remote.windows == Some(true) {
                    // Windows draws its last lines at the top, and leaves the cursor anywhere.
                    // The exit code is always 0 there, but an error comes before Mandor is shown.
                    let row = if since.elapsed() < STARTED {
                        LAST_LINES
                    } else {
                        1
                    };
                    execute!(stdout(), MoveTo(0, row))?;
                }
                return Ok(code.unwrap_or(1));
            }
        }
        // Also while that computer is still starting.
        println!(
            "No connection to {}. Trying again, Ctrl+C to stop.",
            remote.address
        );
        sleep(RETRY);
    }
}

/// `mandor remote share <site>...` adds sites, `mandor remote share off [site]...` stops some or
/// all of them.
pub fn share(base: &Path, words: &[String]) -> Result<()> {
    let remote = match words.split_first() {
        Some((first, sites)) if first == "off" => Remote::unshare(base, &sites.join(" "))?,
        _ => Remote::add(base, &words.join(" "))?,
    };
    if !remote.share {
        println!("Not shared any more.");
        return Ok(());
    }
    println!(
        "Shared with {} while mandor remote is open:",
        remote.address
    );
    for site in &remote.sites {
        println!("  {site}  there on 127.0.0.1:{}", bridge::port(site));
    }
    println!("Stop with: mandor remote share off [site]");
    Ok(())
}

/// Stop everything there and lock its vault. Returns what it said.
pub fn lock(base: &Path) -> Result<String> {
    let mut remote = Remote::load(base);
    remote.know(base, false)?;
    let mut ssh = remote.ssh();
    ssh.args(["-o", "BatchMode=yes", "--", &remote.address]);
    ssh.arg(remote.command("mandor lock")).stdin(Stdio::null());
    let out = ssh.output().context("cannot run ssh")?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_string();
    if !out.status.success() {
        bail!("{} was not locked. {}", remote.address, text(&out.stderr));
    }
    Ok(text(&out.stdout))
}

/// Show it in a new terminal window, so that both can be used side by side. macOS only.
pub fn window(base: &Path, app: Option<&str>) -> Result<()> {
    let Some(app) = app.filter(|app| WINDOWS.contains(app)) else {
        bail!("open a new terminal window yourself, and type there: mandor remote");
    };
    let quote = |path: &Path| format!("'{}'", path.to_string_lossy().replace('\'', r"'\''"));
    let program = quote(&crate::process::program()?);
    let script = base.join("run/remote.command");
    let text = format!(
        "#!/bin/sh\nexport MANDOR_HOME={}\nexec {program} remote\n",
        quote(base)
    );
    fs::write(&script, text)?;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700))?;
    let mut open = Command::new("/usr/bin/open");
    let out = open.args(["-b", app]).arg(script).output()?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_address_and_what_is_known() {
        let base = crate::tests::temp_dir();
        for bad in ["", "-oProxyCommand=x", "a b", "a\nb"] {
            assert!(Remote::set(&base, bad).is_err(), "{bad}");
        }
        let mut remote = Remote::set(&base, " ana@pc ").unwrap();
        assert_eq!(remote.address, "ana@pc");
        remote.windows = Some(true);
        remote.save(&base).unwrap();
        assert_eq!(Remote::set(&base, "ana@pc").unwrap(), remote);
        assert_eq!(Remote::load(&base), remote);
        assert!(remote.command("mandor").starts_with("wsl --cd ~ env "));
        let other = Remote::set(&base, "server").unwrap();
        assert_eq!(other.windows, None);
        assert_eq!(
            other.command("mandor lock"),
            "env MANDOR_REMOTE=1 bash -lc \"mandor lock\""
        );
    }

    #[test]
    fn sharing_adds_and_removes_single_sites() {
        let base = crate::tests::temp_dir();
        Remote::set(&base, "ana@pc").unwrap();
        assert!(Remote::add(&base, "").is_err());
        Remote::add(&base, "a.test:80").unwrap();
        let now = Remote::add(&base, "b.test:81 a.test:80").unwrap();
        assert_eq!(now.sites, ["a.test:80", "b.test:81"]);
        assert!(Remote::unshare(&base, "c.test:1").is_err());
        let now = Remote::unshare(&base, "a.test:80").unwrap();
        assert!(now.share && now.sites == ["b.test:81"]);
        assert!(!Remote::unshare(&base, "b.test:81").unwrap().share);
        // What was switched off is not shared again by accident.
        let now = Remote::add(&base, "a.test:80").unwrap();
        assert!(now.share && now.sites == ["a.test:80"]);
        assert!(!Remote::unshare(&base, "").unwrap().share);
    }
}
