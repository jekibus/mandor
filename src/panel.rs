//! Right column for a leader: issue and PR lists with checkboxes, and their buttons.

mod list;

use std::path::PathBuf;

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph, Wrap};

pub use self::list::{JOIN, List};
use crate::github::{Item, Kind, LIMIT, Tone};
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
    Find,
    Refresh,
    /// Pick which status to show.
    Status,
    /// Show more issues.
    More,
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
        (Click::Find, "[FIND]".to_string(), Style::new()),
        (Click::Refresh, "[REFRESH]".to_string(), Style::new()),
    ];
    match kind {
        Kind::Issues => {
            let name = match checked {
                0 => "PLAN".to_string(),
                n => format!("PLAN {n}"),
            };
            let mut row = vec![button(Click::Plan, &name, any, Color::LightGreen)];
            row.extend(tools);
            vec![row]
        }
        Kind::Prs => vec![
            vec![
                button(Click::Review, "REVIEW", any, Color::LightGreen),
                button(Click::Fix, "FIX", any, Color::LightGreen),
                button(Click::Merge, "MERGE", checked == 1, Color::LightYellow),
            ],
            tools.to_vec(),
        ],
    }
}

/// What a status is called on screen.
pub fn status_name(status: Option<&str>) -> &str {
    match status {
        None => "ALL",
        Some("") => "NONE",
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
    let block = block.title(" GITHUB ");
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
    let tabs = vec![tab(Kind::Issues, "ISSUES"), tab(Kind::Prs, "PRS")];
    hits.buttons(f, row(y), tabs);
    f.render_widget(Paragraph::new(list.state()).dim(), row(y + 1));
    y += 3;
    let issues = *kind == Kind::Issues;
    if issues && list.has_board() {
        let name = status_name(list.status.as_deref());
        let text = format!("[STATUS: {}]", clip(name, width.saturating_sub(10)));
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
        let more = (Click::More, format!("[MORE {hidden}]"), Style::new());
        actions.insert(0, vec![more]);
    }
    let bottom = inner.bottom().saturating_sub(actions.len() as u16);
    for (n, buttons) in actions.into_iter().enumerate() {
        hits.buttons(f, row(bottom + n as u16), buttons);
    }

    let height = bottom.saturating_sub(y + 1);
    let room = Rect::new(inner.x + 1, y, width as u16, height).intersection(inner);
    let empty = match kind {
        Kind::Issues if list.status.is_some() => "No open issues with this status.",
        Kind::Issues => "No open issues.",
        Kind::Prs => "No open PRs.",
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
        // Only projects with a board need the extra line.
        Kind::Issues if list.items().iter().all(|i| i.status.is_none()) => 2,
        Kind::Issues => 3,
        Kind::Prs => 3,
    };
    let shown = usize::from(room.height / rows);
    let first = list.first.min(items.len().saturating_sub(shown));
    for item in items.into_iter().skip(first).take(shown) {
        let place = Rect::new(room.x, y, room.width, rows);
        draw_item(f, place, item, list.checked.contains(&item.number));
        hits.0.push((Click::Toggle(item.number), place));
        y += rows;
    }
    list.first = first;
    hits
}

fn draw_item(f: &mut Frame, area: Rect, item: &Item, on: bool) {
    let width = usize::from(area.width);
    let mark = if on { "[x] " } else { "[ ] " };
    let number = format!("#{} ", item.number);
    let (head, tail) = split(&item.title, width.saturating_sub(mark.len() + number.len()));
    let style = match on {
        true => Style::new().bold(),
        false => Style::new(),
    };
    let indent = |text: &str| format!("    {}", clip(text, width.saturating_sub(4)));
    let mut lines = vec![
        Line::from(vec![
            Span::styled(mark, style),
            Span::styled(number, style.fg(Color::LightCyan)),
            Span::styled(head, style),
        ]),
        Line::styled(indent(&tail), style),
    ];
    if let Some((text, tone)) = &item.status {
        let color = match tone {
            Tone::Good => Style::new().fg(Color::LightGreen),
            Tone::Wait => Style::new().fg(Color::LightYellow),
            Tone::Bad => Style::new().fg(Color::LightRed),
            Tone::Plain => Style::new().dim(),
        };
        lines.push(Line::styled(indent(text), color));
    }
    f.render_widget(Paragraph::new(lines), area);
}

/// Split a title into two lines, between two words if possible.
fn split(text: &str, width: usize) -> (String, String) {
    if text.chars().count() <= width {
        return (text.to_string(), String::new());
    }
    let head: String = text.chars().take(width + 1).collect();
    let cut = head.rfind(' ').unwrap_or_else(|| {
        let end = text.char_indices().nth(width);
        end.map_or(text.len(), |(i, _)| i)
    });
    (
        text[..cut].to_string(),
        text[cut..].trim_start().to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_titles_between_words() {
        let two = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(split("import CSV", 10), two("import CSV", ""));
        assert_eq!(split("import data CSV", 12), two("import data", "CSV"));
        assert_eq!(split("import data CSV", 10), two("import", "data CSV"));
        assert_eq!(split("ééééé", 3), two("ééé", "éé"));
    }
}
