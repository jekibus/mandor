//! Right column: tabs, the list of git changes, and the file tree.

mod git;

use std::collections::HashSet;
use std::path::PathBuf;

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};

pub use self::git::Buttons;
use super::{Change, Status, Tree};
use crate::columns::spinner;
use crate::gitops::Doing;
use crate::language::{say, t};
use crate::text::{clip, short_path};

/// Column width, with its border, that fits the full tab names.
const WIDE: u16 = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tab {
    /// Issues and PRs of the leader, also while one of its workers is open.
    GitHub,
    Details,
    Git,
    #[default]
    File,
}

impl Tab {
    pub fn lists_files(self) -> bool {
        matches!(self, Self::File | Self::Git)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Click {
    Tab(Tab),
    Project(PathBuf),
    /// A changed file, opened as a diff.
    Change(String),
    /// A file in the tree, opened with its full content.
    File(String),
    Folder(String),
    Refresh,
    Find,
    /// Check one file, or all of them.
    Pick(String),
    PickAll,
    Fetch,
    Pull,
    Push,
    Commit,
    Discard,
    Abort(Doing),
    /// Stop the running git command.
    Stop,
}

#[derive(Default)]
pub struct Hits(pub Vec<(Click, Rect)>);

impl Hits {
    pub fn at(&self, pos: Position) -> Option<Click> {
        let hit = self.0.iter().find(|(_, area)| area.contains(pos));
        hit.map(|(click, _)| click.clone())
    }
}

/// Tabs on the top border of the column, in place of its title.
pub fn tabs(f: &mut Frame, area: Rect, on: Tab) -> Hits {
    let mut hits = Hits::default();
    // Clear the old title on this line first.
    let top = Rect { height: 1, ..area };
    f.render_widget(Clear, top);
    f.render_widget(Block::new().borders(Borders::LEFT | Borders::TOP), top);
    let mut x = area.x + 1;
    let names = match area.width {
        WIDE.. => [t("FILE"), t("GIT"), t("GITHUB"), t("DETAILS")],
        _ => [t("FILE"), t("GIT"), t("GH"), t("INFO")],
    };
    let all = [Tab::File, Tab::Git, Tab::GitHub, Tab::Details];
    for (tab, name) in all.into_iter().zip(names) {
        let text = format!("[{name}]");
        let place = Rect::new(x, area.y, text.len() as u16, 1).intersection(area);
        let style = match tab == on {
            true => Style::new().fg(Color::LightCyan).bold(),
            false => Style::new(),
        };
        f.render_widget(Paragraph::new(text).style(style), place);
        x += place.width + 1;
        hits.0.push((Click::Tab(tab), place));
    }
    hits
}

/// What is drawn below the tabs.
pub struct Page<'a> {
    pub projects: &'a [PathBuf],
    pub project: &'a PathBuf,
    /// The base branch, for the description.
    pub base: Option<&'a str>,
    pub status: Option<&'a Status>,
    pub tree: Option<&'a Tree>,
    pub error: Option<&'a str>,
    /// The file open in the center.
    pub shown: Option<&'a str>,
    /// Only for a leader's project. Workers go through the Inbox.
    pub buttons: Option<Buttons<'a>>,
    /// Full paths that are being opened.
    pub opening: &'a HashSet<PathBuf>,
}

impl Page<'_> {
    fn opens(&self, path: &str) -> bool {
        !self.opening.is_empty() && self.opening.contains(&self.project.join(path))
    }
}

/// Dimmed and without a click, until the file is open in its own app.
fn opening(deep: usize, path: &str, width: usize) -> Line<'static> {
    const NOTE: &str = " OPENING";
    let name = path.rsplit('/').next().unwrap_or(path);
    let indent = "  ".repeat(deep);
    let room = width.saturating_sub(indent.len() + 2 + t(NOTE).len());
    Line::from(vec![
        Span::raw(format!("{indent}{} ", spinner())).light_yellow(),
        Span::raw(format!("{:<room$}", clip(name, room))).dim(),
        Span::raw(t(NOTE)).light_yellow(),
    ])
}

/// `first`: the first visible line, kept from going past the end.
pub fn draw(f: &mut Frame, area: Rect, page: &Page, first: &mut usize, hits: &mut Hits) {
    let block = Block::new().borders(Borders::LEFT | Borders::TOP);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let width = usize::from(inner.width.saturating_sub(1));
    let row = |y: u16| Rect::new(inner.x + 1, y, width as u16, 1).intersection(inner);
    let mut y = inner.y;
    if page.projects.len() > 1 {
        for path in page.projects {
            let mark = if path == page.project { "(•)" } else { "( )" };
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let text = clip(&format!("{mark} {name}"), width);
            f.render_widget(Paragraph::new(text).dim(), row(y));
            hits.0.push((Click::Project(path.clone()), row(y)));
            y += 1;
        }
    }
    let mut bottom = inner.bottom().saturating_sub(1);
    let mut buttons = vec![(Click::Refresh, t("[REFRESH]"))];
    if page.tree.is_some() {
        buttons.insert(0, (Click::Find, t("[FIND]")));
    }
    let mut place = row(bottom);
    place = git::put(f, place, hits, buttons);

    if let Some((buttons, status)) = page.buttons.as_ref().zip(page.status) {
        if let Some(doing) = status.doing {
            git::put(f, place, hits, vec![(Click::Abort(doing), t("[ABORT]"))]);
        }
        bottom = bottom.saturating_sub(1);
        buttons.bottom(f, row(bottom), hits, status);
    }
    let mut lines: Vec<(Line, Option<Click>)> = Vec::new();
    if let Some(status) = page.status {
        for text in summary(status, page) {
            f.render_widget(Paragraph::new(clip(&text, width)).dim(), row(y));
            y += 1;
        }
        let picked = page.buttons.as_ref().map(|b| b.picked);
        if let Some(buttons) = &page.buttons {
            buttons.top(f, row(y), hits);
            y += 1;
        }
        let line = |c: &Change| {
            if page.opens(&c.path) {
                return (opening(0, &c.path, width), None);
            }
            let on = page.shown == Some(c.path.as_str());
            let line = change(c, width, on, picked.map(|p| p.contains(&c.path)));
            (line, Some(Click::Change(c.path.clone())))
        };
        lines.extend(status.changes.iter().map(line));
    }
    if let Some(tree) = page.tree {
        for (deep, path, open) in tree.rows() {
            if open.is_none() && page.opens(path) {
                lines.push((opening(deep, path, width), None));
                continue;
            }
            let name = path.rsplit('/').next().unwrap_or(path);
            let mark = match open {
                Some(true) => "▾ ",
                Some(false) => "▸ ",
                None => "  ",
            };
            let text = clip(&format!("{}{mark}{name}", "  ".repeat(deep)), width);
            let line = match open {
                Some(_) => Line::from(text).light_cyan(),
                None if page.shown == Some(path) => Line::from(text).bold().reversed(),
                None => Line::from(text),
            };
            let click = match open {
                Some(_) => Click::Folder(path.into()),
                None => Click::File(path.into()),
            };
            lines.push((line, Some(click)));
        }
    }
    y += 1;
    let room = usize::from(bottom.saturating_sub(y + 1));
    if let Some(error) = page.error {
        let place = Rect::new(inner.x + 1, y, width as u16, room as u16).intersection(inner);
        let text = Paragraph::new(error).light_red().wrap(Wrap { trim: true });
        return f.render_widget(text, place);
    }
    *first = (*first).min(lines.len().saturating_sub(room));
    for (line, click) in lines.into_iter().skip(*first).take(room) {
        f.render_widget(Paragraph::new(line), row(y));
        // The checkbox is in front of the file name.
        if let (Some(Click::Change(path)), Some(_)) = (&click, &page.buttons) {
            let mark = Rect { width: 4, ..row(y) };
            hits.0
                .push((Click::Pick(path.clone()), mark.intersection(row(y))));
        }
        hits.0.extend(click.map(|c| (c, row(y))));
        y += 1;
    }
}

fn summary(status: &Status, page: &Page) -> [String; 2] {
    let count = |pick: fn((usize, usize)) -> usize| -> usize {
        let lines = status.changes.iter().filter_map(|c| c.lines);
        lines.map(pick).sum()
    };
    let mut branch = match (status.branch.as_str(), page.base) {
        ("", _) => t("(no branch)").into(),
        (name, Some(base)) => say!("{} from {}", name, base),
        (name, None) => name.to_string(),
    };
    if let (Some(_), Some((ahead, behind))) = (&page.buttons, status.apart) {
        branch += &format!("  ↑{ahead} ↓{behind}");
    }
    if let Some(note) = page.buttons.as_ref().and_then(|b| b.note) {
        return [branch, note.into()];
    }
    if let Some(doing) = status.doing {
        let left = status.changes.iter().filter(|c| c.kind == 'U').count();
        return [branch, say!("In a {}, conflicts: {}", doing.name(), left)];
    }
    let total = match status.changes.len() {
        0 => t("No changes.").into(),
        n => {
            let files = if n == 1 { t("file") } else { t("files") };
            format!("{n} {files} +{} -{}", count(|l| l.0), count(|l| l.1))
        }
    };
    [branch, total]
}

/// `picked`: its checkbox, if any.
fn change(c: &Change, width: usize, on: bool, picked: Option<bool>) -> Line<'static> {
    let mark = match picked {
        Some(true) => "[x] ",
        Some(false) => "[ ] ",
        None => "",
    };
    let (added, removed) = match c.lines {
        Some((added, removed)) => (format!(" +{added}"), format!(" -{removed}")),
        None => (t(" binary").into(), String::new()),
    };
    let room = width.saturating_sub(mark.len() + 2 + added.len() + removed.len());
    // The file name matters most, so the front of the path is cut.
    let path = short_path(c.path.as_ref(), "\0".as_ref(), room);
    let color = match c.kind {
        'A' | '?' => Color::Green,
        'D' | 'U' => Color::Red,
        _ => Color::Yellow,
    };
    let style = match on {
        true => Style::new().bold().reversed(),
        false => Style::new(),
    };
    Line::from(vec![
        Span::raw(mark),
        Span::styled(format!("{} ", c.kind), color),
        Span::styled(format!("{path:<room$}"), style),
        Span::raw(added).green(),
        Span::raw(removed).red(),
    ])
}
