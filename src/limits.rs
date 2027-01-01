//! Usage limits of each account, from the numbers Claude Code sends to the statusline.

mod view;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::language::say;
use crate::text::now;
pub use view::{Hits, height, numbers, popup, section};

/// From here it is yellow, and from here there is a warning.
pub const HIGH: u8 = 70;
pub const FULL: u8 = 90;
/// The reset time from two sessions can differ by a few seconds.
const SAME: u64 = 60;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub used: f64,
    /// When it goes back to zero, in seconds since 1970.
    pub resets: u64,
}

impl Window {
    /// Percent used. Zero if the time has passed.
    pub fn percent(&self) -> u8 {
        if self.resets <= now() {
            return 0;
        }
        self.used.clamp(0.0, 100.0) as u8
    }

    /// A session that was idle for long can send old numbers. Within the same time window,
    /// usage can only go up.
    fn newer(old: Option<Self>, new: Option<Self>) -> Option<Self> {
        let (Some(a), Some(b)) = (old, new) else {
            return new.or(old);
        };
        Some(match b.resets.abs_diff(a.resets) <= SAME {
            true if b.used > a.used => b,
            true => a,
            false if b.resets > a.resets => b,
            false => a,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
    /// Last updated.
    pub at: u64,
}

impl Usage {
    /// Read the statusline data. Empty if the account has not answered anything yet.
    pub fn read(data: &Value) -> Option<Self> {
        let window = |name: &str| {
            let w = &data["rate_limits"][name];
            Some(Window {
                used: w["used_percentage"].as_f64()?,
                resets: w["resets_at"].as_f64()? as u64,
            })
        };
        let (five_hour, seven_day) = (window("five_hour"), window("seven_day"));
        five_hour.or(seven_day)?;
        Some(Self {
            five_hour,
            seven_day,
            at: now(),
        })
    }

    /// The fullest window.
    fn worst(&self) -> Option<(u8, &'static str, u64)> {
        let all = [(self.five_hour, "5h"), (self.seven_day, "7d")];
        let all = all.into_iter();
        all.filter_map(|(w, name)| w.map(|w| (w.percent(), name, w.resets)))
            .max_by_key(|w| w.0)
    }
}

/// Open sessions: number, name, and estimated cost.
pub type Open = (usize, String, Option<f64>);

/// Accounts to choose from, and their percent used if known.
pub type Choice = (String, Option<u8>);

#[derive(Default)]
pub struct Limits {
    file: PathBuf,
    /// Accounts on this laptop.
    pub names: Vec<String>,
    accounts: BTreeMap<String, Usage>,
    /// Estimated cost of each session: leader name or worker ID.
    pub costs: HashMap<String, f64>,
}

impl Limits {
    pub fn load(base: &Path, names: Vec<String>) -> Self {
        let file = base.join("limits.json");
        Self {
            accounts: read(&file),
            file,
            names,
            costs: HashMap::new(),
        }
    }

    pub fn get(&self, account: &str) -> Usage {
        self.accounts.get(account).copied().unwrap_or_default()
    }

    /// Record news from one session. `session` is the leader name or worker ID.
    pub fn record(&mut self, account: &str, session: &str, data: &str) -> Result<()> {
        let data: Value = serde_json::from_str(data).context("invalid limits")?;
        if let Some(cost) = data["cost"]["total_cost_usd"].as_f64() {
            self.costs.insert(session.into(), cost);
        }
        let Some(new) = Usage::read(&data) else {
            return Ok(());
        };
        let old = self.get(account);
        let usage = Usage {
            five_hour: Window::newer(old.five_hour, new.five_hour),
            seven_day: Window::newer(old.seven_day, new.seven_day),
            at: new.at,
        };
        self.accounts.insert(account.into(), usage);
        // The statusline is called often, so the file is only written when the numbers change.
        let same = (old.five_hour, old.seven_day) == (usage.five_hour, usage.seven_day);
        if same && new.at.saturating_sub(old.at) < SAME {
            return Ok(());
        }
        // Another open Mandor may have recorded another account.
        let mut saved = read(&self.file);
        saved.insert(account.into(), usage);
        let temp = self.file.with_extension("json.tmp");
        fs::write(&temp, serde_json::to_vec_pretty(&saved)?)?;
        fs::rename(&temp, &self.file).context("cannot save the limits")
    }

    pub fn choices(&self, accounts: &[String]) -> Vec<Choice> {
        let choice = |a: &String| (a.clone(), self.used(a));
        accounts.iter().map(choice).collect()
    }

    /// Percent of the fullest window.
    pub fn used(&self, account: &str) -> Option<u8> {
        self.get(account).worst().map(|w| w.0)
    }

    /// Warning for an account that is almost used up.
    pub fn warning(&self, account: &str) -> Option<String> {
        let (used, window, resets) = self.get(account).worst()?;
        let left = remaining(resets.saturating_sub(now()));
        (used >= FULL).then(|| {
            say!(
                "!! {} has used {}% of its {} limit, resets in {}.",
                account,
                used,
                window,
                left
            )
        })
    }
}

/// A broken file is ignored: the numbers come again from Claude.
fn read(file: &Path) -> BTreeMap<String, Usage> {
    let bytes = fs::read(file).unwrap_or_default();
    serde_json::from_slice(&bytes).unwrap_or_default()
}

fn remaining(seconds: u64) -> String {
    let (d, h, m) = (seconds / 86_400, seconds / 3600 % 24, seconds / 60 % 60);
    match (d, h) {
        (0, 0) => format!("{m}m"),
        (0, _) => format!("{h}h {m}m"),
        _ => format!("{d}d {h}h"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(used: f64, resets: u64) -> String {
        format!(
            r#"{{"rate_limits":{{"five_hour":{{"used_percentage":{used},"resets_at":{resets}}}}},
"cost":{{"total_cost_usd":0.5}}}}"#
        )
    }

    #[test]
    fn old_numbers_never_replace_newer_ones() {
        let base = crate::tests::temp_dir();
        let mut limits = Limits::load(&base, vec!["job".into(), "me".into()]);
        let soon = now() + 3600;
        let used = |l: &Limits| l.choices(&["job".into()])[0].1;
        assert_eq!(used(&limits), None);
        limits.record("job", "alfa", &data(92.6, soon)).unwrap();
        assert_eq!(used(&limits), Some(92));
        assert!(limits.warning("job").unwrap().contains("92% of its 5h"));
        // Another session that was idle for long sends old numbers.
        limits.record("job", "b", &data(40.0, soon + 5)).unwrap();
        assert_eq!(used(&limits), Some(92));
        // The next window starts from the bottom again.
        limits
            .record("job", "alfa", &data(3.0, soon + 18_000))
            .unwrap();
        assert_eq!(used(&limits), Some(3));
        assert_eq!(limits.warning("job"), None);
        limits.record("job", "alfa", &data(80.0, soon)).unwrap();
        assert_eq!(used(&limits), Some(3));
        assert_eq!(limits.costs["alfa"], 0.5);

        // Saved, and an update without numbers does not erase anything.
        let mut again = Limits::load(&base, Vec::new());
        again.record("job", "alfa", "{}").unwrap();
        assert_eq!(used(&again), Some(3));
        // The time has passed, so it is back to zero.
        again.record("me", "c", &data(99.0, now() - 10)).unwrap();
        assert_eq!(again.choices(&["me".into()])[0].1, Some(0));
        assert_eq!(remaining(7860), "2h 11m");
        assert_eq!(remaining(273_600), "3d 4h");
    }
}
