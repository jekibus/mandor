//! Base branch choices for a new worker, which is also the PR target.

use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::language::{say, t};
use crate::worker::git;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bases {
    pub names: Vec<String>,
    pub selected: String,
    /// What the leader proposed, even if that branch turns out not to exist.
    pub suggested: Option<String>,
    /// The project has no remote, so the branches are local.
    pub local: bool,
    likely: Vec<String>,
}

impl Bases {
    /// Fetch the branch list from the remote. Order of the initial choice: the leader's proposal,
    /// the user's last choice in this project, `dev`, then the main branch. `dev` comes first
    /// because a mistake there is safer than one on `main`.
    pub fn load(root: &Path, suggested: Option<&str>, last: Option<&str>) -> Result<Self> {
        let local = git(root, &["remote", "get-url", "origin"]).is_err();
        let (names, main) = match local {
            true => {
                let format = "--format=%(refname:lstrip=2)";
                let list = git(root, &["for-each-ref", format, "refs/heads"])?;
                let main = git(root, &["symbolic-ref", "-q", "--short", "HEAD"]).ok();
                let names = list.lines().map(String::from).collect();
                (names, main.map(|m| m.trim().to_string()))
            }
            false => {
                let ask = ["ls-remote", "--symref", "origin", "HEAD", "refs/heads/*"];
                read_remote(&git(root, &ask).context("cannot reach the remote")?)
            }
        };
        Self::choose(names, main.as_deref(), suggested, last, local)
    }

    fn choose(
        names: Vec<String>,
        main: Option<&str>,
        suggested: Option<&str>,
        last: Option<&str>,
        local: bool,
    ) -> Result<Self> {
        let mut likely: Vec<String> = Vec::new();
        let order = [
            suggested,
            last,
            Some("dev"),
            Some("develop"),
            main,
            Some("main"),
            Some("master"),
        ];
        for name in order.into_iter().flatten() {
            if names.iter().any(|n| n == name) && !likely.iter().any(|n| n == name) {
                likely.push(name.into());
            }
        }
        let Some(selected) = likely.first().or(names.first()).cloned() else {
            bail!("this project has no branches yet");
        };
        // A fixed order, so that button positions do not depend on the initial choice.
        likely.sort_by_key(|n| names.iter().position(|x| x == n));
        Ok(Self {
            names,
            selected,
            suggested: suggested.map(String::from),
            local,
            likely,
        })
    }

    /// Shown as buttons. The selected one is always included.
    pub fn shown(&self) -> Vec<&String> {
        let mut shown: Vec<&String> = self.likely.iter().take(4).collect();
        if !shown.contains(&&self.selected) {
            shown.insert(0, &self.selected);
        }
        shown
    }

    pub fn note(&self) -> String {
        let mut notes = Vec::new();
        match &self.suggested {
            Some(name) if !self.names.contains(name) => {
                notes.push(say!(
                    "!! The leader suggested {}, but that branch does not exist.",
                    name
                ));
            }
            Some(name) => notes.push(say!("Suggested by the leader: {}.", name)),
            None => {}
        }
        if self.local {
            notes.push(t("!! No remote: push and PR are not available.").into());
        }
        notes.join(" ")
    }
}

fn read_remote(text: &str) -> (Vec<String>, Option<String>) {
    let mut names = Vec::new();
    let mut main = None;
    for (left, name) in text.lines().filter_map(|l| l.split_once('\t')) {
        if let Some(head) = left.strip_prefix("ref: refs/heads/") {
            main = Some(head.to_string());
        } else if let Some(name) = name.strip_prefix("refs/heads/") {
            names.push(name.to_string());
        }
    }
    (names, main)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(suggested: Option<&str>, last: Option<&str>) -> Bases {
        let text = "ref: refs/heads/main\tHEAD\n1\tHEAD\n1\trefs/heads/dev\n\
2\trefs/heads/feat/1\n1\trefs/heads/main\n3\trefs/heads/release\n";
        let (names, main) = read_remote(text);
        Bases::choose(names, main.as_deref(), suggested, last, false).unwrap()
    }

    #[test]
    fn remembers_choice_and_never_picks_missing_branch() {
        assert_eq!(pick(None, None).selected, "dev");
        assert_eq!(pick(None, Some("release")).selected, "release");
        assert_eq!(pick(Some("main"), Some("release")).selected, "main");
        let missing = pick(Some("develop"), Some("already-deleted"));
        assert_eq!(missing.selected, "dev");
        assert!(
            missing
                .note()
                .contains("develop, but that branch does not exist")
        );
        assert_eq!(missing.shown(), ["dev", "main"]);
        assert!(Bases::choose(vec![], None, None, None, true).is_err());
    }
}
