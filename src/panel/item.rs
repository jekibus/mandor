//! Drawing one issue or PR.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::list::{JOIN, Mark};
use crate::github::{Item, Tone};
use crate::text::clip;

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
    // The mark is the most important, so the status is cut first.
    let label = note.map_or(String::new(), |n| clip(&n.text(), room));
    if let Some((text, tone)) = &item.status {
        let color = self::tone(*tone);
        let gap = if label.is_empty() {
            0
        } else {
            JOIN.chars().count()
        };
        let left = room.saturating_sub(label.chars().count() + gap);
        if left > 3 {
            last.push(Span::styled(clip(text, left), color));
            last.extend((gap > 0).then(|| Span::raw(JOIN).dim()));
        }
    }
    let color = if locked {
        Color::LightCyan
    } else {
        Color::LightMagenta
    };
    last.push(Span::styled(label, color));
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
}
