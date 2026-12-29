//! Branches and tags attached to a commit.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Local,
    Remote,
    Tag,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ref {
    pub kind: Kind,
    /// Without `refs/heads/` and the like, for example `origin/dev`.
    pub name: String,
    /// The branch that is checked out.
    pub current: bool,
}

impl Ref {
    pub fn local(name: &str) -> Self {
        Self {
            kind: Kind::Local,
            name: name.into(),
            current: false,
        }
    }

    /// Full name, so that it is not mixed up or read as an option.
    pub fn full(&self) -> String {
        let folder = match self.kind {
            Kind::Local => "heads",
            Kind::Remote => "remotes",
            Kind::Tag => "tags",
        };
        format!("refs/{folder}/{}", self.name)
    }
}

/// From `%D` with `--decorate=full`: "HEAD -> refs/heads/dev, tag: refs/tags/v1".
pub fn refs(text: &str) -> Vec<Ref> {
    let one = |part: &str| {
        let (current, name) = match part.strip_prefix("HEAD -> ") {
            Some(name) => (true, name),
            None => (false, part.strip_prefix("tag: ").unwrap_or(part)),
        };
        let kinds = [
            ("refs/heads/", Kind::Local),
            ("refs/remotes/", Kind::Remote),
            ("refs/tags/", Kind::Tag),
        ];
        let mut found = kinds.into_iter();
        let (name, kind) = found.find_map(|(p, k)| Some((name.strip_prefix(p)?, k)))?;
        // `origin/HEAD` only points to the main branch.
        let real = kind != Kind::Remote || !name.ends_with("/HEAD");
        real.then(|| Ref {
            kind,
            name: name.into(),
            current,
        })
    };
    text.split(", ").filter_map(one).collect()
}
