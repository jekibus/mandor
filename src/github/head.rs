//! The branch of a PR that a worker will continue.

use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use super::gh;

/// Branches that may never receive a direct push.
const SHARED: [&str; 6] = ["dev", "develop", "main", "master", "staging", "production"];

#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    pub number: u64,
    pub title: String,
    pub branch: String,
    pub base: String,
    pub author: String,
    /// The PR was created by the GitHub account Mandor uses.
    pub mine: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pr {
    title: String,
    state: String,
    is_cross_repository: bool,
    head_ref_name: String,
    base_ref_name: String,
    author: Author,
}

#[derive(Deserialize)]
struct Author {
    login: String,
}

/// Read the PR's branch, and refuse if it is not safe to continue.
pub fn head(project: &Path, number: u64) -> Result<Head> {
    let fields = "title,state,isCrossRepository,headRefName,baseRefName,author";
    let text = gh(
        project,
        &["pr", "view", &number.to_string(), "--json", fields],
        "",
    )?;
    let pr: Pr = serde_json::from_str(&text).context("cannot read the answer from gh")?;
    judge(&pr, number)?;
    // A branch that was the target of another PR is shared, for example dev -> main.
    let base = format!("--base={}", pr.head_ref_name);
    let args = ["pr", "list", &base, "--state", "all", "--limit", "1"];
    let args = [&args[..], &["--json", "number", "--jq", "length"]].concat();
    if gh(project, &args, "")? != "0" {
        bail!(
            "{} is a shared branch, workers cannot push to it",
            pr.head_ref_name
        );
    }
    let me = gh(project, &["api", "user", "--jq", ".login"], "")?;
    Ok(Head {
        number,
        title: pr.title,
        branch: pr.head_ref_name,
        base: pr.base_ref_name,
        mine: pr.author.login == me,
        author: pr.author.login,
    })
}

fn judge(pr: &Pr, number: u64) -> Result<()> {
    if pr.state != "OPEN" {
        bail!("PR #{number} is no longer open");
    }
    if pr.is_cross_repository {
        bail!("PR #{number} comes from a fork, so Mandor cannot push to it");
    }
    if SHARED.contains(&pr.head_ref_name.as_str()) {
        bail!(
            "{} is a shared branch, workers cannot push to it",
            pr.head_ref_name
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_unsafe_prs() {
        let judge = |state: &str, fork: bool, branch: &str| {
            let pr = Pr {
                title: "text".into(),
                state: state.into(),
                is_cross_repository: fork,
                head_ref_name: branch.into(),
                base_ref_name: "main".into(),
                author: Author {
                    login: "my-login".into(),
                },
            };
            judge(&pr, 5).is_ok()
        };
        assert!(judge("OPEN", false, "feat/5"));
        assert!(!judge("MERGED", false, "feat/5"));
        assert!(!judge("OPEN", true, "feat/5"));
        assert!(!judge("OPEN", false, "dev"));
    }
}
