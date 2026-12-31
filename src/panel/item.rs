//! Drawing one issue or PR.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::list::{JOIN, Mark};
use crate::github::{Item, Tone};
use crate::text::clip;

/// Less room than this says nothing.
const SHORT: usize = 4;

/// The first login, and how many more.
fn who(all: &[String], room: usize) -> Option<String> {
    let more = match all.len() {
        0 | 1 => String::new(),
        n => format!(" +{}", n - 1),
    };
    let name = clip(all.first()?, room.saturating_sub(more.len()));
    Some(name + &more)
}

pub fn draw_item(f: &mut Frame, area: Rect, item: &Item, on: bool, note: Option<&Mark>) {
    let width = usize::from(area.width);
    let locked = note.is_some_and(Mark::locked);
    let mark = match (on, note) {
        (true, _) => "[x] ",
        (_, None) => "[ ] ",
        (_, Some(Mark::Planned)) => "[~] ",
        // Without brackets, because it cannot be checked.
        (_, Some(Mark::Worker(_))) => " ●  ",
    };
    let number = format!("#{} ", item.number);
    let (head, tail) = split(&item.title, width.saturating_sub(4 + number.len()));
    let style = match on {
        true => Style::new().bold(),
        false if locked => Style::new().dim(),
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
    let room = width.saturating_sub(4);
    let mut last = vec![Span::raw("    ")];
    // The mark is the most important, then the status, so the name is cut first.
    let label = note.map_or(String::new(), |n| clip(&n.text(), room));
    let size = |text: &str| text.chars().count();
    let mut left = room.saturating_sub(size(&label));
    if !label.is_empty() {
        left = left.saturating_sub(size(JOIN));
    }
    let mut parts = Vec::new();
    if let Some((text, tone)) = item.status.as_ref().filter(|_| left >= SHORT) {
        let text = clip(text, left);
        left = left.saturating_sub(size(&text) + size(JOIN));
        parts.push(Span::styled(text, self::tone(*tone)));
    }
    if left >= SHORT {
        parts.extend(who(&item.who, left).map(|text| Span::raw(text).dim()));
    }
    if !label.is_empty() {
        let color = match locked {
            true => Color::LightCyan,
            false => Color::LightMagenta,
        };
        parts.push(Span::styled(label, color));
    }
    for (i, part) in parts.into_iter().enumerate() {
        last.extend((i > 0).then(|| Span::raw(JOIN).dim()));
        last.push(part);
    }
    lines.push(Line::from(last));
    f.render_widget(Paragraph::new(lines), area);
}

pub fn tone(tone: Tone) -> Style {
    match tone {
        Tone::Good => Style::new().fg(Color::LightGreen),
        Tone::Wait => Style::new().fg(Color::LightYellow),
        Tone::Bad => Style::new().fg(Color::LightRed),
        Tone::Plain => Style::new().dim(),
    }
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

    #[test]
    fn names_who_works_on_it() {
        let all = ["jana".to_string(), "bo".to_string()];
        assert_eq!(who(&[], 20), None);
        assert_eq!(who(&all[..1], 20).unwrap(), "jana");
        assert_eq!(who(&all, 20).unwrap(), "jana +1");
        assert_eq!(who(&all, 6).unwrap(), "ja… +1");
    }
}
