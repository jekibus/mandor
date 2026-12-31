//! Mandor keeps running without a terminal.
//!
//! Three processes: the client in the user's terminal, a host in the background, and the screen
//! with all sessions. The host owns the PTY of the screen, so a lost terminal does not stop it.

mod client;
mod host;
mod wire;

use std::ffi::OsString;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};

pub use self::client::run as open;
pub use self::host::run as host;

/// First argument of the background processes. Not for users.
pub const HOST: &str = "--host";
pub const SCREEN: &str = "--screen";
/// The data folder of the Mandor this program runs in.
const INSIDE: &str = "MANDOR_INSIDE";

fn socket(base: &Path) -> PathBuf {
    base.join("run/screen.sock")
}

pub fn running(base: &Path) -> bool {
    UnixStream::connect(socket(base)).is_ok()
}

/// Stop Mandor and all its sessions, as with [Y QUIT].
pub fn stop(base: &Path) -> Result<()> {
    let mut stream = UnixStream::connect(socket(base))?;
    wire::Frame::Stop.write(&mut stream)?;
    let deadline = Instant::now() + Duration::from_secs(20);
    while running(base) {
        if Instant::now() > deadline {
            bail!("Mandor does not stop");
        }
        sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// Opening Mandor in one of its own terminals would show it inside itself, without end.
fn is_inside(value: Option<OsString>, base: &Path) -> bool {
    value.is_some_and(|inside| Path::new(&inside) == base)
}

/// Called by the screen: let go of the terminal, everything keeps running.
pub fn detach() {
    signal(unsafe { libc::getppid() }, libc::SIGUSR1);
}

fn signal(pid: i32, sig: i32) {
    // 0, 1, and negative numbers mean other processes.
    if pid > 1 {
        unsafe { libc::kill(pid, sig) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_refuses_inside_the_same_mandor() {
        let base = Path::new("/data");
        assert!(is_inside(Some("/data".into()), base));
        assert!(!is_inside(Some("/other".into()), base));
        assert!(!is_inside(None, base));
    }
}
