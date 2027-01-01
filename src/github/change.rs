//! Changes to issues, PRs, and releases that a leader proposes. Mandor makes them after the user
//! approved exactly what is shown.

mod apply;
mod diff;
mod new;
mod parse;
mod prepare;
#[cfg(test)]
mod tests;

use std::path::Path;

use anyhow::{Context, Result};
use serde_json::Value;

use super::pull::NewPr;
use super::{Kind, gh};

/// Above the changed lines of a text. The Inbox colours what follows.
pub const LINES: &str = crate::language::en("━━ Changed lines ━━");

/// What the leader wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub kind: Kind,
    /// Issue or PR. 0 for a release or a new PR.
    pub number: u64,
    pub act: Act,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Edit(Edit),
    Comment(String),
    /// With the reason of an issue: `completed`, `not_planned`, or `duplicate`.
    Close(Option<String>),
    Reopen,
    /// Turn a PR into a draft, or back.
    Draft(bool),
    Review(Verdict, String),
    /// Run the failed CI jobs of a PR again.
    Rerun,
    Release(Release),
    /// A PR between two branches, without a worker.
    New(NewPr),
}

/// Empty parts stay as they are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edit {
    pub title: Option<String>,
    pub body: Option<String>,
    pub label: Vec<String>,
    pub unlabel: Vec<String>,
    pub assign: Vec<String>,
    pub unassign: Vec<String>,
    pub reviewer: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Verdict {
    Comment,
    Approve,
    Changes,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Release {
    pub tag: String,
    /// Branch or commit. After `plan` always the full commit.
    pub target: String,
    pub title: String,
    pub body: String,
    pub draft: bool,
    pub prerelease: bool,
}

/// Checked against GitHub, so that what the user approves is what will happen.
#[derive(Clone, Debug, PartialEq)]
pub struct Planned {
    pub change: Change,
    /// Owner and name.
    pub repo: String,
    /// What it is called in a list.
    pub label: String,
    pub note: String,
    pub text: String,
    pub before: Before,
}

/// How it was when it was proposed. If this is different later, nothing is changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Before {
    pub title: String,
    pub body: String,
    pub open: bool,
    /// The newest commit of a PR.
    pub head: String,
    pub draft: bool,
    /// Failed CI runs.
    pub runs: Vec<u64>,
}

impl Change {
    /// What the Inbox calls it.
    pub fn name(&self) -> &'static str {
        let pr = self.kind == Kind::Prs;
        match (&self.act, pr) {
            (Act::Edit(_), false) => "edit issue",
            (Act::Edit(_), true) => "edit PR",
            (Act::Comment(_), false) => "issue comment",
            (Act::Comment(_), true) => "PR comment",
            (Act::Close(_), false) => "close issue",
            (Act::Close(_), true) => "close PR",
            (Act::Reopen, false) => "reopen issue",
            (Act::Reopen, true) => "reopen PR",
            (Act::Draft(true), _) => "make PR a draft",
            (Act::Draft(false), _) => "PR ready for review",
            (Act::Review(..), _) => "PR review",
            (Act::Rerun, _) => "run failed CI again",
            (Act::Release(_), _) => "new release",
            (Act::New(_), _) => "new PR",
        }
    }

    /// Decided one by one, never with others: a tag can start a deploy, and PRs should be read.
    pub fn alone(&self) -> bool {
        matches!(self.act, Act::Release(_) | Act::New(_))
    }
}

/// How to reach GitHub: method, path, and what to send. Replaced in tests.
type Call<'a> = &'a dyn Fn(&str, &str, Option<Value>) -> Result<Value>;

fn call(dir: &Path, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
    let mut args = vec!["api", "--method", method, path];
    let input = body.map(|b| b.to_string()).unwrap_or_default();
    if !input.is_empty() {
        args.extend(["--input", "-"]);
    }
    let text = gh(dir, &args, &input)?;
    match text.as_str() {
        "" => Ok(Value::Null),
        text => serde_json::from_str(text).context("cannot read the answer from gh"),
    }
}

pub use self::parse::{is_change, parse};

/// Reads GitHub and checks the change. Changes nothing.
pub fn plan(project: &Path, change: &Change) -> Result<Planned> {
    let call: Call = &|method, path, body| call(project, method, path, body);
    match &change.act {
        Act::New(pr) => new::plan(project, new::repo(call)?, change, pr),
        _ => prepare::plan(call, change),
    }
}

pub fn apply(project: &Path, planned: &Planned) -> Result<String> {
    apply::apply(
        &|method, path, body| call(project, method, path, body),
        planned,
    )
}
