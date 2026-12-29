//! Content of one list in the right column, and when it is fetched again.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use anyhow::Result;

use crate::github::Item;
use crate::text::ago;

/// While this column is visible, its list is refreshed this often.
const REFRESH: Duration = Duration::from_secs(5 * 60);
/// Closing and opening the column within a short time does not fetch again.
const RECENT: Duration = Duration::from_secs(30);

/// Issues or PRs of one project.
#[derive(Default)]
pub struct List {
    /// Empty if it was never fetched successfully.
    pub items: Option<Vec<Item>>,
    /// Error of the last fetch. The old list is still shown.
    pub error: Option<String>,
    loading: bool,
    /// The last fetch, successful or not.
    fetched: Option<Instant>,
    pub checked: BTreeSet<u64>,
    /// The first visible issue or PR.
    pub first: usize,
}

impl List {
    pub fn items(&self) -> &[Item] {
        self.items.as_deref().unwrap_or_default()
    }

    /// It is time to fetch again. `opened`: the column was just opened.
    pub fn stale(&self, opened: bool) -> bool {
        let limit = if opened { RECENT } else { REFRESH };
        !self.loading && self.fetched.is_none_or(|t| t.elapsed() >= limit)
    }

    /// `false` if the previous fetch is not done yet.
    pub fn start(&mut self) -> bool {
        !std::mem::replace(&mut self.loading, true)
    }

    /// What was checked stays checked, unless it was closed.
    pub fn finish(&mut self, result: Result<Vec<Item>>) {
        self.loading = false;
        self.fetched = Some(Instant::now());
        self.error = result.as_ref().err().map(|e| format!("{e:#}"));
        if let Ok(items) = result {
            let open = |n: &u64| items.iter().any(|i| i.number == *n);
            self.checked.retain(open);
            self.items = Some(items);
        }
    }

    pub fn status(&self) -> String {
        match (self.loading, self.fetched) {
            (true, _) => "updating...".into(),
            (_, Some(_)) if self.error.is_some() => "update failed".into(),
            (_, Some(time)) => format!("updated {}", ago(time.elapsed().as_secs())),
            _ => String::new(),
        }
    }

    pub fn toggle(&mut self, number: u64) {
        if !self.checked.remove(&number) {
            self.checked.insert(number);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refreshes_every_five_minutes() {
        let mut list = List::default();
        assert!(list.stale(false) && list.start());
        assert!(!list.stale(false) && !list.start(), "still fetching");
        let issue = |number| Item {
            number,
            title: "text".into(),
            status: None,
        };
        list.finish(Ok(vec![issue(1), issue(2)]));
        list.toggle(1);
        list.toggle(2);
        assert!(!list.stale(true), "just fetched");
        list.fetched = Instant::now().checked_sub(RECENT);
        assert!(list.stale(true) && !list.stale(false));
        list.fetched = Instant::now().checked_sub(REFRESH);
        assert!(list.stale(false));
        // Failed: the old list stays, and it is not tried again right away.
        list.finish(Err(anyhow::anyhow!("limit")));
        assert_eq!(list.items().len(), 2);
        assert!(!list.stale(false));
        list.finish(Ok(vec![issue(2)]));
        assert_eq!(list.checked, BTreeSet::from([2]));
    }
}
