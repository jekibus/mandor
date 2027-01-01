//! Content of one list in the right column, and when it is fetched again.

use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

use anyhow::Result;

use crate::github::Item;
use crate::language::{self, say, t};
use crate::text::ago;

/// While this column is visible, its list is refreshed this often.
const REFRESH: Duration = Duration::from_secs(5 * 60);
/// Closing and opening the column within a short time does not fetch again.
const RECENT: Duration = Duration::from_secs(30);

/// What Mandor is doing with an issue.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// Sent to a leader with [PLAN]. It can still be checked, to plan it again.
    Planned,
    /// The worker that works on it, or is proposed for it.
    Worker(String),
}

impl Mark {
    pub fn locked(&self) -> bool {
        matches!(self, Self::Worker(_))
    }

    pub fn text(&self) -> String {
        match self {
            Self::Planned => t("planned").into(),
            Self::Worker(name) => format!("worker {name}"),
        }
    }
}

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
    /// Issues Mandor is working on. Set again at every draw.
    pub marks: HashMap<u64, Mark>,
    /// The first visible issue or PR.
    pub first: usize,
    /// Only show issues with this status. Empty: issues without one.
    pub status: Option<String>,
    /// How many times [MORE] was clicked.
    pub more: usize,
    /// Show all issues in progress, not only a few.
    pub all_busy: bool,
}

/// Issues shown at first, and added by each [MORE].
const PAGE: usize = 20;
/// Between the statuses of an issue that is on several boards.
pub const JOIN: &str = " · ";

fn has_status(item: &Item, wanted: &str) -> bool {
    match &item.status {
        Some((text, _)) => text.split(JOIN).any(|name| name == wanted),
        None => wanted.is_empty(),
    }
}

impl List {
    pub fn items(&self) -> &[Item] {
        self.items.as_deref().unwrap_or_default()
    }

    fn locked(&self, item: &Item) -> bool {
        self.marks.get(&item.number).is_some_and(Mark::locked)
    }

    /// Issues a worker is busy with. They are shown apart, whatever their status is.
    pub fn busy(&self) -> Vec<&Item> {
        self.items().iter().filter(|i| self.locked(i)).collect()
    }

    /// Whether the board says that this issue is in progress. Without a board nobody knows, so then
    /// it is.
    pub fn in_progress(&self, number: u64) -> bool {
        let item = self.items().iter().find(|i| i.number == number);
        match item.map(|i| &i.status) {
            Some(Some((text, _))) => {
                let text = text.to_lowercase();
                ["wip", "progress", "doing"]
                    .iter()
                    .any(|n| text.contains(n))
            }
            _ => !self.items().iter().any(|i| i.status.is_some()),
        }
    }

    /// The other issues to show, and how many more match. Checked ones are always shown, so that
    /// nothing hidden is sent to the leader.
    pub fn page(&self) -> (Vec<&Item>, usize) {
        let room = PAGE * (self.more + 1);
        let mut matching = 0;
        let mut hidden = 0;
        let shown = |item: &&Item| {
            let wanted = self.status.as_ref();
            let fits = wanted.is_none_or(|status| has_status(item, status));
            matching += usize::from(fits);
            let show = self.checked.contains(&item.number) || (fits && matching <= room);
            hidden += usize::from(fits && !show);
            show
        };
        let free = self.items().iter().filter(|i| !self.locked(i));
        let shown = free.filter(shown).collect();
        (shown, hidden)
    }

    /// Statuses in use and their number of issues, the most used first.
    pub fn statuses(&self) -> Vec<(String, usize)> {
        let mut all: Vec<(String, usize)> = Vec::new();
        for item in self.items() {
            let text = item.status.as_ref().map_or("", |(text, _)| text);
            for name in text.split(JOIN) {
                match all.iter_mut().find(|(n, _)| n == name) {
                    Some((_, count)) => *count += 1,
                    None => all.push((name.to_string(), 1)),
                }
            }
        }
        all.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        all
    }

    /// Picking a status is possible, because this project has a board.
    pub fn has_board(&self) -> bool {
        self.status.is_some() || self.items().iter().any(|i| i.status.is_some())
    }

    /// It is time to fetch again. `opened`: the column was just opened.
    pub fn stale(&self, opened: bool) -> bool {
        let limit = if opened { RECENT } else { REFRESH };
        !self.loading && self.fetched.is_none_or(|t| t.elapsed() >= limit)
    }

    /// Something changed on GitHub, so fetch it again the next time it is shown.
    pub fn hurry(&mut self) {
        self.fetched = None;
    }

    /// `false` if the previous fetch is not done yet.
    pub fn start(&mut self) -> bool {
        !std::mem::replace(&mut self.loading, true)
    }

    /// What was checked stays checked, unless it was closed.
    pub fn finish(&mut self, result: Result<Vec<Item>>) {
        self.loading = false;
        self.fetched = Some(Instant::now());
        self.error = result.as_ref().err().map(language::error);
        if let Ok(items) = result {
            let open = |n: &u64| items.iter().any(|i| i.number == *n);
            self.checked.retain(open);
            self.items = Some(items);
        }
    }

    pub fn state(&self) -> String {
        match (self.loading, self.fetched) {
            (true, _) => t("updating...").into(),
            (_, Some(_)) if self.error.is_some() => t("update failed").into(),
            (_, Some(time)) => say!("updated {}", ago(time.elapsed().as_secs())),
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
    use crate::github::Tone;

    #[test]
    fn refreshes_every_five_minutes() {
        let mut list = List::default();
        assert!(list.stale(false) && list.start());
        assert!(!list.stale(false) && !list.start(), "still fetching");
        let issue = |number| Item {
            number,
            title: "text".into(),
            status: None,
            branch: None,
            who: Vec::new(),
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

    #[test]
    fn shows_twenty_issues_of_the_picked_status() {
        let issue = |number| Item {
            number,
            title: "text".into(),
            status: match number {
                0..30 => Some(("Backlog".into(), Tone::Plain)),
                30..33 => Some(("Todo · WIP".into(), Tone::Wait)),
                _ => None,
            },
            branch: None,
            who: Vec::new(),
        };
        let mut list = List {
            items: Some((0..35).map(issue).collect()),
            ..List::default()
        };
        let page = |list: &List| {
            let (shown, hidden) = list.page();
            (shown.len(), hidden)
        };
        assert_eq!(page(&list), (20, 15));
        list.more = 1;
        assert_eq!(page(&list), (35, 0));
        list.more = 0;
        list.toggle(34);
        assert_eq!(page(&list), (21, 14), "checked ones stay visible");
        list.status = Some("WIP".into());
        assert_eq!(page(&list), (4, 0));
        list.checked.clear();
        assert_eq!(page(&list), (3, 0));
        list.status = Some(String::new());
        assert_eq!(page(&list), (2, 0));
        let own = |name: &str, count| (name.to_string(), count);
        let want = [
            own("Backlog", 30),
            own("Todo", 3),
            own("WIP", 3),
            own("", 2),
        ];
        assert_eq!(list.statuses(), want);
    }
}
