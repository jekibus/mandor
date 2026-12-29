//! The user's own git commands in a project folder. Leaders and workers cannot use them.

pub mod menu;
mod plan;
pub mod popup;
mod refs;
mod remote;
mod run;
mod write;

use std::path::PathBuf;

pub use self::plan::{Plan, plan};
pub use self::refs::{Kind, Ref, refs};
pub use self::run::{Runner, doing};

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Fetch,
    Pull,
    Push(Ref),
    Merge(Ref),
    Switch(Ref),
    Revert(String),
    Soft(String),
    Hard(String),
    /// The name, and the commit it is created at.
    Branch(String, String),
    Tag(String, String),
    /// The checked files and the message. An empty message is only for finishing a merge.
    Commit(Vec<String>, String),
    /// Put these files back to the last commit.
    Discard(Vec<String>),
    Abort(Doing),
}

/// Git work that stopped halfway, for example because of a conflict.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Doing {
    Merge,
    Revert,
    CherryPick,
    Rebase,
}

impl Doing {
    pub fn name(self) -> &'static str {
        match self {
            Self::Merge => "merge",
            Self::Revert => "revert",
            Self::CherryPick => "cherry-pick",
            Self::Rebase => "rebase",
        }
    }
}

pub enum Done {
    Text(String),
    /// Conflicting files, for the user to resolve.
    Conflict(Vec<String>),
    /// The next step needs approval.
    Next(Op),
}

impl Op {
    /// Shown while it is running.
    pub fn doing(&self) -> &'static str {
        match self {
            Self::Fetch => "fetching...",
            Self::Pull => "pulling...",
            Self::Push(_) => "pushing...",
            Self::Merge(_) => "merging...",
            Self::Switch(_) => "switching...",
            Self::Revert(_) => "reverting...",
            Self::Soft(_) | Self::Hard(_) => "resetting...",
            Self::Branch(..) | Self::Tag(..) => "creating...",
            Self::Discard(_) => "discarding...",
            Self::Commit(..) => "committing...",
            Self::Abort(_) => "aborting...",
        }
    }
}

/// One command running in a folder.
pub struct Running {
    pub dir: PathBuf,
    pub text: &'static str,
    pub runner: Runner,
}

#[cfg(test)]
mod tests;
