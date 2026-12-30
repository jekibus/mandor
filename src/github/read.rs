//! `mandor gh …`: the parts of `gh` that only read, for the leader.

use std::path::Path;

use anyhow::{Result, bail};

use super::{WARNING, gh, shorten};

const ALLOWED: [(&str, &[&str]); 7] = [
    ("issue", &["list", "view", "status"]),
    ("pr", &["list", "view", "diff", "checks", "status"]),
    ("run", &["list", "view"]),
    ("workflow", &["list", "view"]),
    ("release", &["list", "view"]),
    ("label", &["list"]),
    ("project", &["list", "view", "item-list", "field-list"]),
];

/// Only listed commands, so that new ones in `gh` are refused until they are added here.
pub fn check(args: &[String]) -> Result<()> {
    let [group, verb, rest @ ..] = args else {
        bail!("use: gh --project <folder> <command> <subcommand> ...");
    };
    let mut allowed = ALLOWED.iter();
    if !allowed.any(|(g, verbs)| g == group && verbs.contains(&verb.as_str())) {
        let all = ALLOWED.map(|(g, verbs)| format!("{g} {}", verbs.join("|")));
        bail!(
            "`gh {group} {verb}` is not allowed. Only reading is possible: {}",
            all.join(", ")
        );
    }
    for arg in rest {
        let name = arg.split('=').next().unwrap_or(arg);
        // Short options can be joined, such as `-cw`.
        let short = arg.starts_with('-') && !arg.starts_with("--");
        if name == "--web" || (short && arg.contains('w')) {
            bail!("{arg}: opening a browser is not possible, use long options");
        }
        if name == "--repo" || (short && arg.contains('R')) || arg.contains("://") {
            bail!("{arg}: only the project's own repo can be read, use numbers and long options");
        }
    }
    Ok(())
}

pub fn read(project: &Path, args: &[String]) -> Result<String> {
    check(args)?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let text = gh(project, &args, "")?;
    let text = if text.is_empty() {
        "Nothing found."
    } else {
        &text
    };
    Ok(format!("{WARNING}\n\n{}", shorten(text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reading_is_allowed() {
        let ok = |text: &str| {
            let args: Vec<_> = text.split(' ').map(String::from).collect();
            check(&args).is_ok()
        };
        for good in [
            "issue list --label bug --json number,title",
            "issue view 12 --comments",
            "pr checks 12",
            "project item-list 3 --owner org --format json",
        ] {
            assert!(ok(good), "{good}");
        }
        for bad in [
            "pr merge 12",
            "pr create --title a",
            "issue close 12",
            "api repos/a/b",
            "auth token",
            "--repo a/b pr list",
            "issue",
            "issue view 12 --web",
            "issue view 12 -cw",
            "issue list -Ra/b",
            "issue list --repo=a/b",
            "pr view https://github.com/a/b/pull/1",
        ] {
            assert!(!ok(bad), "{bad}");
        }
    }
}
