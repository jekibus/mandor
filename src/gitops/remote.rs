//! Pull, and switching to a branch that may only exist on the remote.

use crate::language::{say, t};
use anyhow::{Context, Result, bail};

use super::{Done, Kind, Op, Ref, Runner};

impl Runner {
    /// `origin/dev` becomes `origin` and `dev`. A remote name can contain a slash.
    fn split(&self, name: &str) -> Option<(String, String)> {
        let remotes = self.git(&["remote"]).ok()?;
        remotes.lines().find_map(|r| {
            let rest = name.strip_prefix(r)?.strip_prefix('/')?;
            Some((r.to_string(), rest.to_string()))
        })
    }

    /// Remote to push to: the one the branch already uses, or `origin`.
    pub fn remote(&self, target: &Ref) -> String {
        let key = format!("branch.{}.remote", target.name);
        let found = match target.kind {
            Kind::Local => self.git(&["config", "--get", &key]).ok(),
            _ => None,
        };
        let found = found.map(|r| r.trim().to_string());
        found
            .filter(|r| !r.is_empty() && r != ".")
            .unwrap_or("origin".into())
    }

    /// Fast-forward only. If both sides have new commits, the merge is confirmed first.
    pub(super) fn pull(&self) -> Result<Done> {
        self.branch()
            .context("no branch is open, so there is nothing to pull into")?;
        let args = ["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"];
        let upstream = self.git(&args);
        let upstream = upstream.context("this branch is not on the remote yet, PUSH it first")?;
        let upstream = upstream.trim();
        self.git(&["fetch"])?;
        let behind = self.count(&["HEAD..@{u}"])?;
        if behind == 0 {
            return Ok(Done::Text(t("Already up to date.").into()));
        }
        if self.count(&["@{u}..HEAD"])? > 0 {
            return Ok(Done::Next(Op::Merge(Ref {
                kind: Kind::Remote,
                name: upstream.into(),
                current: false,
            })));
        }
        self.git(&["merge", "--ff-only", "@{u}"])?;
        Ok(Done::Text(say!("Pulled {} commits.", behind)))
    }

    pub(super) fn switch(&self, to: &Ref) -> Result<String> {
        let name = match to.kind {
            Kind::Tag => {
                self.git(&["switch", "--detach", &to.full()])?;
                return Ok(say!("Opened tag {}, without a branch.", to.name));
            }
            Kind::Local => to.name.clone(),
            Kind::Remote => self.split(&to.name).context("unknown remote")?.1,
        };
        if name.starts_with('-') {
            bail!("this branch name is not supported");
        }
        if self.has(&format!("refs/heads/{name}")) {
            self.git(&["switch", &name])?;
        } else {
            self.git(&["switch", "-c", &name, "--track", &to.full()])?;
        }
        Ok(say!("Switched to {}.", name))
    }
}
