//! Keeps the Mac from sleeping while Claude works, with macOS's own `caffeinate`. The display still
//! turns off and locks as usual.

use std::io;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// Work moves between leader and workers, with short pauses in between.
const GRACE: Duration = Duration::from_secs(60);
/// Below this battery percentage the Mac may sleep, so that it does not run empty.
const LOW: u32 = 20;
const CHECK: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Awake {
    /// Absent in tests, and then nothing is started.
    pub start: Option<fn() -> io::Result<Child>>,
    /// Tells whether the battery is nearly empty. Absent in tests.
    pub battery: Option<fn() -> bool>,
    /// Pushes and the like that are running for the user.
    pub tasks: usize,
    child: Option<Child>,
    /// When something was last working.
    worked: Option<Instant>,
    low: Arc<AtomicBool>,
    checked: Option<Instant>,
}

/// `-i` also counts on battery, `-s` only while charging.
/// `-w` ends it with Mandor, also after a crash.
pub fn caffeinate() -> io::Result<Child> {
    Command::new("/usr/bin/caffeinate")
        .args(["-i", "-s", "-w", &std::process::id().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

/// On battery, and nearly empty. Unknown counts as no.
pub fn battery_low() -> bool {
    let out = Command::new("/usr/bin/pmset").args(["-g", "batt"]).output();
    out.is_ok_and(|out| is_low(&String::from_utf8_lossy(&out.stdout)))
}

fn is_low(text: &str) -> bool {
    let percent = text.split_once('%').and_then(|(before, _)| {
        let digits = before.rsplit(|c: char| !c.is_ascii_digit()).next()?;
        digits.parse::<u32>().ok()
    });
    text.contains("'Battery Power'") && percent.is_some_and(|p| p < LOW)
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
        self.check_battery(now);
        if self.low.load(Ordering::Relaxed) {
            return self.stop();
        }
        // Someone else may have stopped it.
        let gone = |c: &mut Child| !matches!(c.try_wait(), Ok(None));
        if self.child.as_mut().is_none_or(gone) {
            // Without it, the Mac sleeps as it always did.
            self.child = self.start.and_then(|start| start().ok());
        }
    }

    /// In another thread, so that the screen never waits for it.
    fn check_battery(&mut self, now: Instant) {
        let fresh = |t: Instant| now.duration_since(t) < CHECK;
        let Some(battery) = self.battery.filter(|_| !self.checked.is_some_and(fresh)) else {
            return;
        };
        self.checked = Some(now);
        let low = self.low.clone();
        thread::spawn(move || low.store(battery(), Ordering::Relaxed));
    }

    /// The Mac is really kept awake now.
    pub fn holding(&self) -> bool {
        self.child.is_some()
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
        awake.low.store(true, Ordering::Relaxed);
        awake.update(true, true);
        assert!(!awake.holding(), "the battery is nearly empty");
        awake.low.store(false, Ordering::Relaxed);
        awake.update(true, true);
        assert!(awake.holding(), "charging again");
    }

    #[test]
    fn checks_the_battery_while_working() {
        let mut awake = Awake::default();
        awake.battery = Some(|| true);
        awake.update(true, false);
        assert!(awake.checked.is_none(), "nothing works");
        awake.update(true, true);
        crate::tests::wait("battery", || awake.low.load(Ordering::Relaxed));
    }

    #[test]
    fn low_only_on_battery_below_the_limit() {
        let text = |from: &str, percent: u32| {
            format!(
                "Now drawing from '{from}'\n -InternalBattery-0 (id=1234)\t{percent}%; 2:10 remaining"
            )
        };
        assert!(is_low(&text("Battery Power", 19)));
        assert!(!is_low(&text("Battery Power", 20)));
        assert!(!is_low(&text("AC Power", 5)));
        assert!(
            !is_low("Now drawing from 'AC Power'"),
            "a Mac without a battery"
        );
    }
}
