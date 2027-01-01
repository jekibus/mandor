//! Git tree: commit history with its branch lines.

use std::path::Path;

use anyhow::Result;
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::git;
use crate::gitops::{Kind, Ref, refs};
use crate::language::{self, t};
use crate::text::clip;

/// This many of the latest commits, so that large repos stay fast.
const COMMITS: &str = "--max-count=500";
const WHO: usize = 14;
/// Colours of the branch lines, changing per column.
const LANES: [Color; 5] = [
    Color::LightCyan,
    Color::LightMagenta,
    Color::LightYellow,
    Color::LightGreen,
    Color::LightRed,
];

#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub id: String,
    /// Branches and tags on this commit.
    names: String,
    pub refs: Vec<Ref>,
    author: String,
    age: String,
    title: String,
}

/// One line: the branch lines, and the commit if there is one on that line.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    graph: String,
    commit: Option<Commit>,
}

pub fn read(dir: &Path) -> Result<Vec<Step>> {
    let format = "--format=%x1f%h%x1f%D%x1f%an%x1f%ar%x1f%s";
    let args = [
        "log",
        "--graph",
        "--no-color",
        "--decorate=full",
        "--no-show-signature",
        "--branches",
        "--remotes",
        "--tags",
        COMMITS,
        format,
        "HEAD",
        "--",
    ];
    Ok(parse(&git(dir, &args)?))
}

fn parse(text: &str) -> Vec<Step> {
    let clean = |t: &str| t.chars().filter(|c| !c.is_control()).collect::<String>();
    let step = |line: &str| {
        let mut parts = line.splitn(6, '\u{1f}');
        let graph = clean(parts.next().unwrap_or_default());
        let mut next = || parts.next().map(clean);
        let commit = next().map(|id| Commit {
            id,
            refs: refs(&next().unwrap_or_default()),
            author: next().unwrap_or_default(),
            age: next().unwrap_or_default(),
            title: next().unwrap_or_default(),
            names: String::new(),
        });
        let commit = commit.map(|c| Commit {
            names: names(&c.refs),
            ..c
        });
        Step { graph, commit }
    };
    text.lines().map(step).collect()
}

fn names(refs: &[Ref]) -> String {
    let name = |r: &Ref| match (r.current, r.kind) {
        (true, _) => format!("HEAD -> {}", r.name),
        (_, Kind::Tag) => format!("tag: {}", r.name),
        _ => r.name.clone(),
    };
    refs.iter().map(name).collect::<Vec<_>>().join(", ")
}

#[derive(Default)]
pub struct History {
    steps: Option<Vec<Step>>,
    error: Option<String>,
    /// The selected commit, which stays the same even when new commits appear above it.
    selected: Option<String>,
    first: usize,
    /// The selection was just moved by keyboard, so it must be visible.
    follow: bool,
    area: Rect,
    /// The `[MENU]` button below the list.
    pub menu: Rect,
}

impl History {
    pub fn finish(&mut self, loaded: Result<Vec<Step>>) {
        self.error = loaded.as_ref().err().map(language::error);
        if let Ok(steps) = loaded {
            self.steps = Some(steps);
        }
    }

    fn commits(&self) -> impl Iterator<Item = (usize, &str)> {
        let steps = self.steps.iter().flatten().enumerate();
        steps.filter_map(|(i, s)| Some((i, s.commit.as_ref()?.id.as_str())))
    }

    pub fn commit(&self, id: &str) -> Option<&Commit> {
        let mut commits = self.steps.iter().flatten().flat_map(|s| &s.commit);
        commits.find(|c| c.id == id)
    }

    pub fn selected(&self) -> Option<String> {
        let chosen = self.selected.as_deref();
        let mut ids = self.commits().map(|(_, id)| id);
        let found = ids.find(|id| Some(*id) == chosen);
        let found = found.or_else(|| self.commits().next().map(|(_, id)| id));
        found.map(String::from)
    }

    /// Move the selection by this many commits.
    pub fn step(&mut self, by: isize) {
        let chosen = self.selected();
        let ids: Vec<_> = self.commits().map(|(_, id)| id.to_string()).collect();
        let at = ids.iter().position(|id| Some(id) == chosen.as_ref());
        let to = at.unwrap_or(0).saturating_add_signed(by);
        self.selected = ids.get(to.min(ids.len().saturating_sub(1))).cloned();
        self.follow = true;
    }

    pub fn page(&self) -> isize {
        (self.area.height.max(2) - 1) as isize
    }

    /// The lower limit is enforced when drawing.
    pub fn scroll(&mut self, lines: isize) {
        self.first = self.first.saturating_add_signed(lines);
    }

    /// The clicked commit, which also becomes the selection.
    pub fn click(&mut self, pos: Position) -> Option<String> {
        if !self.area.contains(pos) {
            return None;
        }
        let at = self.first + usize::from(pos.y - self.area.y);
        let commit = self.steps.as_ref()?.get(at)?.commit.as_ref()?;
        self.selected = Some(commit.id.clone());
        self.selected.clone()
    }

    /// `note`: the last git command result.
    pub fn draw(&mut self, f: &mut Frame, area: Rect, focused: bool, note: &str) {
        let mut area = area;
        if area.height > 3 {
            area.height -= 1;
            let label = if focused { t("[M MENU]") } else { t("[MENU]") };
            let size = label.len() as u16;
            let foot = Rect::new(area.x + 1, area.bottom(), area.width.saturating_sub(1), 1);
            self.menu = Rect {
                width: size,
                ..foot
            }
            .intersection(foot);
            f.render_widget(Paragraph::new(format!("{label}  {note}")), foot);
        }
        self.area = area;
        let count = self.steps.as_ref().map_or(0, Vec::len);
        let note = match (&self.steps, &self.error) {
            (_, Some(error)) => Some(Span::raw(format!(" {error}")).light_red()),
            (None, _) => Some(Span::raw(t(" loading...")).dim()),
            (Some(steps), _) if steps.is_empty() => Some(Span::raw(t(" No commits yet.")).dim()),
            _ => None,
        };
        if let Some(note) = note {
            let note = Paragraph::new(Line::from(note)).wrap(Wrap { trim: false });
            return f.render_widget(note, area);
        }
        let room = usize::from(area.height);
        let chosen = self.selected();
        if std::mem::take(&mut self.follow) {
            let mut commits = self.commits();
            let at = commits.find(|(_, id)| Some(*id) == chosen.as_deref());
            let at = at.map_or(0, |(i, _)| i);
            drop(commits);
            self.first = self.first.max((at + 1).saturating_sub(room)).min(at);
        }
        self.first = self.first.min(count.saturating_sub(room));
        let steps = self.steps.iter().flatten().skip(self.first).take(room);
        let lines = steps.map(|step| {
            let on = step.commit.as_ref().map(|c| &c.id) == chosen.as_ref();
            line(step, on && focused, usize::from(area.width))
        });
        f.render_widget(Paragraph::new(lines.collect::<Vec<_>>()), area);
    }
}

fn line(step: &Step, on: bool, width: usize) -> Line<'static> {
    let mut spans = vec![Span::raw(" ")];
    for (i, c) in step.graph.chars().enumerate() {
        let shape = match c {
            '*' => '●',
            '|' => '│',
            '/' => '╱',
            '\\' => '╲',
            '_' | '-' => '─',
            other => other,
        };
        let color = LANES[i / 2 % LANES.len()];
        spans.push(Span::styled(shape.to_string(), color));
    }
    let Some(commit) = &step.commit else {
        return Line::from(spans);
    };
    spans.push(Span::raw(format!("{} ", commit.id)).yellow());
    if !commit.names.is_empty() {
        let names = clip(&commit.names, width / 3);
        spans.push(Span::raw(format!("({names}) ")).light_green().bold());
    }
    // Author and age on the right, only if there is enough room.
    let used = Line::from(spans.clone()).width();
    let tail = format!("  {} · {} ", clip(&commit.author, WHO), commit.age);
    let size = Span::raw(tail.as_str()).width();
    let left = width.saturating_sub(used);
    let (room, tail) = match left > size * 2 {
        true => (left - size, tail),
        false => (left, String::new()),
    };
    let title = clip(&commit.title, room);
    let gap = room.saturating_sub(Span::raw(title.as_str()).width());
    let style = match on {
        true => Style::new().reversed(),
        false => Style::new(),
    };
    spans.push(Span::styled(title, style));
    spans.push(Span::raw(" ".repeat(gap)));
    spans.push(Span::raw(tail).dim());
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_graph() {
        let text = "* \u{1f}aaa\u{1f}HEAD -> refs/heads/dev\u{1f}Test\u{1f}1 day ago\u{1f}join | a\n|\\  \n| * \u{1f}bbb\u{1f}\u{1f}Test\u{1f}2 days ago\u{1f}feature\n|/  \n* \u{1f}ccc\u{1f}\u{1f}Test\u{1f}3 days ago\u{1f}first\n";
        let mut history = History::default();
        history.finish(Ok(parse(text)));
        let ids: Vec<_> = history
            .commits()
            .map(|(i, id)| (i, id.to_string()))
            .collect();
        let want = [(0, "aaa"), (2, "bbb"), (4, "ccc")];
        assert_eq!(ids, want.map(|(i, id)| (i, id.to_string())));
        assert_eq!(history.selected().as_deref(), Some("aaa"));
        history.step(1);
        assert_eq!(history.selected().as_deref(), Some("bbb"));
        history.step(9);
        assert_eq!(history.selected().as_deref(), Some("ccc"));
        let steps = history.steps.unwrap();
        let seen = |i: usize| line(&steps[i], false, 60).to_string();
        assert!(seen(0).starts_with(" ● aaa (HEAD -> dev) join | a "));
        assert!(seen(0).ends_with("Test · 1 day ago "));
        assert_eq!(seen(1).trim_end(), " │╲");
        assert!(seen(2).starts_with(" │ ● bbb feature"));
    }
}
