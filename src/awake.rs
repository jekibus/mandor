//! Keeps the Mac from sleeping while Claude works, with macOS's own `caffeinate`. The display still
//! turns off and locks as usual.

use std::io;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Work moves between leader and workers, with short pauses in between.
const GRACE: Duration = Duration::from_secs(2 * 60);

#[derive(Default)]
pub struct Awake {
    /// Absent in tests, and then nothing is started.
    pub start: Option<fn() -> io::Result<Child>>,
    /// Pushes and the like that are running for the user.
    pub tasks: usize,
    child: Option<Child>,
    /// When something was last working.
    worked: Option<Instant>,
}

/// `-s` only counts while charging, so the battery is never drained by this.
/// `-w` ends it with Mandor, also after a crash.
pub fn caffeinate() -> io::Result<Child> {
    Command::new("/usr/bin/caffeinate")
        .args(["-s", "-w", &std::process::id().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

#[cfg(target_os = "macos")]
fn charging() -> bool {
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        /// Seconds left on battery: -1 if not known yet, -2 while on power.
        safe fn IOPSGetTimeRemainingEstimate() -> f64;
    }
    IOPSGetTimeRemainingEstimate() == -2.0
}

#[cfg(not(target_os = "macos"))]
fn charging() -> bool {
    false
}

impl Awake {
    /// Called on every draw. `on`: the user has not turned it off.
    pub fn update(&mut self, on: bool, working: bool) {
        let now = Instant::now();
        if working || self.tasks > 0 {
            self.worked = Some(now);
        }
        let recent = self.worked.is_some_and(|t| now.duration_since(t) < GRACE);
        if !(on && recent) {
            return self.stop();
        }
        // Someone else may have stopped it.
        let gone = |c: &mut Child| !matches!(c.try_wait(), Ok(None));
        if self.child.as_mut().is_none_or(gone) {
            // Without it, the Mac sleeps as it always did.
            self.child = self.start.and_then(|start| start().ok());
        }
    }

    /// The Mac is really kept awake now. On battery, `caffeinate` runs without effect.
    pub fn holding(&self) -> bool {
        self.child.is_some() && charging()
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_while_working_and_shortly_after() {
        let mut awake = Awake::default();
        awake.start = Some(|| Command::new("sleep").arg("60").spawn());
        awake.update(true, false);
        assert!(awake.child.is_none(), "nothing has worked yet");
        awake.update(true, true);
        let first = awake.child.as_ref().unwrap().id();
        awake.update(true, false);
        assert_eq!(awake.child.as_ref().unwrap().id(), first, "a short pause");
        awake.worked = Instant::now().checked_sub(GRACE);
        awake.update(true, false);
        assert!(awake.child.is_none());
        awake.tasks = 1;
        awake.update(true, false);
        assert!(awake.child.is_some(), "a push is running");
        awake.update(false, true);
        assert!(awake.child.is_none(), "turned off");
    }
}
