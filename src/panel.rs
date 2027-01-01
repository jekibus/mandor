//! Right column for a leader: issue and PR lists with checkboxes, and their buttons.

mod busy;
mod item;
mod list;

use std::path::PathBuf;

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

use self::item::draw_item;
pub use self::item::tone;
pub use self::list::{JOIN, List, Mark};
use crate::github::{Kind, LIMIT};
use crate::language::{say, t};
use crate::text::clip;

#[derive(Clone, Debug, PartialEq)]
pub enum Click {
    Project(PathBuf),
    Tab(Kind),
    Toggle(u64),
    Plan,
    Review,
    Fix,
    Merge,
    NewPr,
    Find,
    Refresh,
    /// Pick which status to show.
    Status,
    /// Show more issues.
    More,
    /// Show all issues in progress, or only a few.
    Busy,
}

/// The buttons and lines that are visible now.
#[derive(Default)]
pub struct Hits(Vec<(Click, Rect)>);

impl Hits {
    pub fn at(&self, pos: Position) -> Option<Click> {
        let hit = self.0.iter().find(|(_, area)| area.contains(pos));
        hit.map(|(click, _)| click.clone())
    }

    /// Draw buttons side by side from the left of `area`.
    fn buttons(&mut self, f: &mut Frame, area: Rect, buttons: Vec<(Click, String, Style)>) {
        let mut x = area.x;
        for (click, text, style) in buttons {
            let size = Line::from(text.as_str()).width() as u16;
            let place = Rect::new(x, area.y, size, 1).intersection(area);
            f.render_widget(Paragraph::new(text).style(style), place);
            self.0.push((click, place));
            x += size + 1;
        }
    }
}

/// Buttons below the list, per line. Dimmed if nothing is checked.
fn actions(kind: Kind, checked: usize) -> Vec<Vec<(Click, String, Style)>> {
    let button = |click, name: &str, on: bool, color| {
        let style = match on {
            true => Style::new().fg(color).bold(),
            false => Style::new().dim(),
        };
        (click, format!("[{name}]"), style)
    };
    let any = checked > 0;
    let tools = [
        (Click::Find, t("[FIND]").to_string(), Style::new()),
        (Click::Refresh, t("[REFRESH]").to_string(), Style::new()),
    ];
    let green = Style::new().fg(Color::LightGreen).bold();
    let new = [(Click::NewPr, t("[NEW PR]").to_string(), green)];
    match kind {
        Kind::Issues => {
            let name = match checked {
                0 => t("PLAN").to_string(),
                n => say!("PLAN {}", n),
            };
            let mut row = vec![button(Click::Plan, &name, any, Color::LightGreen)];
            row.extend(tools);
            vec![row]
        }
        Kind::Prs => vec![
            vec![
                button(Click::Review, t("REVIEW"), any, Color::LightGreen),
                button(Click::Fix, t("FIX"), any, Color::LightGreen),
                button(Click::Merge, t("MERGE"), checked == 1, Color::LightYellow),
            ],
            [&new[..], &tools].concat(),
        ],
    }
}

/// What a status is called on screen.
pub fn status_name(status: Option<&str>) -> &str {
    match status {
        None => t("ALL"),
        Some("") => t("NONE"),
        Some(name) => name,
    }
}

/// `projects`: all projects of the leader. `project` is the one being shown.
pub fn draw(
    f: &mut Frame,
    area: Rect,
    projects: &[PathBuf],
    (project, kind): &(PathBuf, Kind),
    list: &mut List,
) -> Hits {
    let mut hits = Hits::default();
    let block = Block::new().borders(Borders::LEFT | Borders::TOP);
    let block = block.title(t(" GITHUB "));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let width = usize::from(inner.width.saturating_sub(1));
    let row = |y: u16| Rect::new(inner.x + 1, y, width as u16, 1).intersection(inner);

    let mut y = inner.y;
    for path in projects {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mark = match (projects.len(), path == project) {
            (1, _) => "",
            (_, true) => "(•) ",
            (_, false) => "( ) ",
        };
        let text = clip(&format!("{mark}{name}"), width);
        f.render_widget(Paragraph::new(text).dim(), row(y));
        hits.0.push((Click::Project(path.clone()), row(y)));
        y += 1;
    }
    let count = list.items().len();
    let tab = |this: Kind, name: &str| {
        let more = if count >= LIMIT { "+" } else { "" };
        let (name, style) = match (this == *kind, &list.items) {
            (true, Some(_)) => (format!("[{name} {count}{more}]"), true),
            (on, _) => (format!("[{name}]"), on),
        };
        let style = match style {
            true => Style::new().fg(Color::LightCyan).bold(),
            false => Style::new(),
        };
        (Click::Tab(this), name, style)
    };
    let tabs = vec![tab(Kind::Issues, t("ISSUES")), tab(Kind::Prs, t("PRS"))];
    hits.buttons(f, row(y), tabs);
    f.render_widget(Paragraph::new(list.state()).dim(), row(y + 1));
    y += 3;
    let issues = *kind == Kind::Issues;
    if issues {
        let below = inner.bottom().saturating_sub(y);
        let place = Rect::new(inner.x + 1, y, width as u16, below).intersection(inner);
        let used = busy::draw(f, place, list, &mut hits);
        // [STATUS] is written on the empty line above the list, so it needs another one.
        y += used + u16::from(used > 0 && list.has_board());
    }
    if issues && list.has_board() {
        let name = status_name(list.status.as_deref());
        let text = say!("[STATUS: {}]", clip(name, width.saturating_sub(10)));
        let style = match list.status {
            Some(_) => Style::new().fg(Color::LightCyan).bold(),
            None => Style::new(),
        };
        hits.buttons(f, row(y - 1), vec![(Click::Status, text, style)]);
        y += 1;
    }
    let (items, hidden) = match issues {
        true => list.page(),
        false => (list.items().iter().collect(), 0),
    };

    let mut actions = actions(*kind, list.checked.len());
    if hidden > 0 {
        let more = (Click::More, say!("[MORE {}]", hidden), Style::new());
        actions.insert(0, vec![more]);
    }
    let bottom = inner.bottom().saturating_sub(actions.len() as u16);
    for (n, buttons) in actions.into_iter().enumerate() {
        hits.buttons(f, row(bottom + n as u16), buttons);
    }

    let height = bottom.saturating_sub(y + 1);
    let room = Rect::new(inner.x + 1, y, width as u16, height).intersection(inner);
    let empty = match kind {
        Kind::Issues if !list.busy().is_empty() => t("No other issues."),
        Kind::Issues if list.status.is_some() => t("No open issues with this status."),
        Kind::Issues => t("No open issues."),
        Kind::Prs => t("No open PRs."),
    };
    let note = match (&list.items, &list.error) {
        (None, Some(error)) => Some((error.as_str(), Style::new().fg(Color::LightRed))),
        (Some(_), _) if items.is_empty() => Some((empty, Style::new().dim())),
        _ => None,
    };
    if let Some((text, style)) = note {
        let text = Paragraph::new(text).style(style);
        f.render_widget(text.wrap(Wrap { trim: true }), room);
    }
    let rows = match kind {
        // Only needed for a board status, a name, or a mark.
        Kind::Issues
            if list.marks.is_empty()
                && list
                    .items()
                    .iter()
                    .all(|i| i.status.is_none() && i.who.is_empty()) =>
        {
            2
        }
        Kind::Issues => 3,
        Kind::Prs => 3,
    };
    let shown = usize::from(room.height / rows);
    let first = list.first.min(items.len().saturating_sub(shown));
    for item in items.into_iter().skip(first).take(shown) {
        let place = Rect::new(room.x, y, room.width, rows);
        let on = list.checked.contains(&item.number);
        draw_item(f, place, item, on, list.marks.get(&item.number));
        hits.0.push((Click::Toggle(item.number), place));
        y += rows;
    }
    list.first = first;
    hits
}
