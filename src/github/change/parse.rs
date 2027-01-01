//! Reads the commands `mandor issue|pr edit|comment|…` `mandor release new`, and
//! `mandor pr new`.

use anyhow::{Context, Result, bail};

use super::{Act, Change, Edit, Release, Verdict, new};
use crate::github::Kind;
use crate::github::pull::NewPr;

const USE: &str = "wrong use of this command, see `mandor --help`";

/// Commands that change an existing issue or PR.
pub fn is_change(verb: &str) -> bool {
    let all = "edit comment close reopen draft ready review rerun";
    all.split(' ').any(|v| v == verb)
}

/// Options with a value, and options without.
struct Options<'a> {
    values: Vec<(&'a str, &'a str)>,
    flags: Vec<&'a str>,
}

impl<'a> Options<'a> {
    fn new(args: &[&'a str], flags: &[&str]) -> Result<Self> {
        let mut all = Self {
            values: Vec::new(),
            flags: Vec::new(),
        };
        let mut args = args.iter();
        while let Some(name) = args.next() {
            if flags.contains(name) {
                all.flags.push(name);
                continue;
            }
            if !name.starts_with("--") {
                bail!("{name}: {USE}");
            }
            let value = args.next();
            let value = value.with_context(|| format!("{name} has no value"))?;
            all.values.push((name, value.trim()));
        }
        Ok(all)
    }

    fn many(&mut self, name: &str) -> Vec<String> {
        let found = self.values.extract_if(.., |(n, _)| *n == name);
        found.map(|(_, value)| value.to_string()).collect()
    }

    fn one(&mut self, name: &str) -> Result<Option<String>> {
        let mut all = self.many(name);
        match (all.pop(), all.is_empty()) {
            (Some(value), true) if value.is_empty() => bail!("{name} is empty"),
            (value, true) => Ok(value),
            _ => bail!("{name} can only be given once"),
        }
    }

    fn need(&mut self, name: &str) -> Result<String> {
        self.one(name)?
            .with_context(|| format!("{name} is missing"))
    }

    fn end(self) -> Result<()> {
        match self.values.first() {
            Some((name, _)) => bail!("{name}: {USE}"),
            None => Ok(()),
        }
    }
}

/// The project folder, and the change.
pub fn parse(args: &[&str]) -> Result<(String, Change)> {
    if let ["pr", "new", rest @ ..] = args {
        return new_pr(Options::new(rest, &["--draft"])?);
    }
    let [group, verb, subject, rest @ ..] = args else {
        bail!(USE);
    };
    let release = *group == "release" && *verb == "new";
    let kind = if *group == "issue" {
        Kind::Issues
    } else {
        Kind::Prs
    };
    let flags: &[&str] = if release {
        &["--draft", "--prerelease"]
    } else {
        &[]
    };
    let mut o = Options::new(rest, flags)?;
    let project = o.need("--project")?;
    let number = match release {
        true => 0,
        false => subject
            .trim_start_matches('#')
            .parse()
            .context("invalid number")?,
    };
    let pr = kind == Kind::Prs;
    let act = match *verb {
        "new" if release => Act::Release(new_release(subject, &mut o)?),
        "edit" => Act::Edit(edit(pr, &mut o)?),
        "comment" => Act::Comment(o.need("--body")?),
        "close" if !pr => Act::Close(Some(reason(o.one("--reason")?.as_deref())?.into())),
        "close" => Act::Close(None),
        "reopen" => Act::Reopen,
        "draft" if pr => Act::Draft(true),
        "ready" if pr => Act::Draft(false),
        "rerun" if pr => Act::Rerun,
        "review" if pr => {
            let verdict = match o.need("--verdict")?.as_str() {
                "comment" => Verdict::Comment,
                "approve" => Verdict::Approve,
                "changes" => Verdict::Changes,
                _ => bail!("--verdict must be comment, approve, or changes"),
            };
            Act::Review(verdict, o.need("--body")?)
        }
        _ => bail!("unknown command: {group} {verb}"),
    };
    o.end()?;
    Ok((project, Change { kind, number, act }))
}

fn reason(text: Option<&str>) -> Result<&'static str> {
    Ok(match text {
        None | Some("completed") => "completed",
        Some("not-planned") => "not_planned",
        Some("duplicate") => "duplicate",
        Some(_) => bail!("--reason must be completed, not-planned, or duplicate"),
    })
}

fn edit(pr: bool, o: &mut Options) -> Result<Edit> {
    let edit = Edit {
        title: o.one("--title")?,
        body: o.one("--body")?,
        label: o.many("--label"),
        unlabel: o.many("--unlabel"),
        assign: o.many("--assign"),
        unassign: o.many("--unassign"),
        reviewer: if pr { o.many("--reviewer") } else { Vec::new() },
    };
    if edit == Edit::default() {
        bail!("say what to change, such as --title or --body");
    }
    one_line(edit.title.as_deref().unwrap_or_default())?;
    let people = edit
        .assign
        .iter()
        .chain(&edit.unassign)
        .chain(&edit.reviewer);
    for name in people {
        // It becomes part of an address.
        let safe = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
        if name.is_empty() || !name.chars().all(safe) {
            bail!("\"{name}\" is not a GitHub login");
        }
    }
    Ok(edit)
}

fn new_release(tag: &str, o: &mut Options) -> Result<Release> {
    let safe = |c: char| c.is_ascii_alphanumeric() || "._-/+".contains(c);
    if !tag.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !tag.chars().all(safe)
        || tag.contains("..")
    {
        bail!("\"{tag}\" cannot be a tag");
    }
    let target = o.need("--target")?;
    if target.starts_with('-') || !target.chars().all(safe) || target.contains("..") {
        bail!("\"{target}\" is not a branch or commit");
    }
    let title = o.one("--title")?.unwrap_or_else(|| tag.into());
    one_line(&title)?;
    Ok(Release {
        tag: tag.into(),
        target,
        title,
        body: o.need("--body")?,
        draft: o.flags.contains(&"--draft"),
        prerelease: o.flags.contains(&"--prerelease"),
    })
}

fn new_pr(mut o: Options) -> Result<(String, Change)> {
    let project = o.need("--project")?;
    let pr = NewPr {
        from: new::branch(o.need("--from")?)?,
        to: new::branch(o.need("--to")?)?,
        title: o.need("--title")?,
        body: o.need("--body")?,
        draft: o.flags.contains(&"--draft"),
    };
    one_line(&pr.title)?;
    o.end()?;
    Ok((project, new::change(pr)))
}

fn one_line(title: &str) -> Result<()> {
    if title.contains('\n') {
        bail!("the title must be one line");
    }
    Ok(())
}
