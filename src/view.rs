//! Screen layout, terminal content, and confirmation popups.

use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Term, point_to_viewport};
use alacritty_terminal::vte::ansi::{Color as TermColor, CursorShape, NamedColor};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};

use crate::language::{say, t};
use crate::text::wrap;

const LEFT: u16 = 28;
const RIGHT: u16 = 32;
/// Below this width the left column starts hidden so that the terminal stays readable.
const NARROW: u16 = 70;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Areas {
    pub left: Rect,
    /// Bottom part of the left column.
    pub limits: Rect,
    /// List of proposals, above the limits.
    pub inbox: Rect,
    /// Center column: the tabs and their content.
    pub center: Rect,
    /// Claude's screen in the center column.
    pub terminal: Rect,
    pub right: Rect,
    pub bar: Rect,
}

/// The right column starts open if the terminal is still at least this wide.
const WIDE: u16 = 120;

/// Columns to show. `None` means following the screen width.
#[derive(Clone, Copy, Default)]
pub struct Panels {
    pub left: Option<bool>,
    pub right: Option<bool>,
}

impl Panels {
    pub fn left_shown(self, width: u16) -> bool {
        self.left.unwrap_or(width >= NARROW)
    }

    pub fn right_shown(self, width: u16) -> bool {
        self.right.unwrap_or(width >= WIDE)
    }
}

pub fn areas(full: Rect, panels: Panels) -> Areas {
    let [main, bar] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(full);
    let mut left = 0;
    if panels.left_shown(full.width) {
        left = LEFT.min(full.width / 2);
    }
    let mut right = 0;
    if panels.right_shown(full.width) {
        right = RIGHT.min((full.width - left) / 2);
    }
    let [left, terminal, right] = Layout::horizontal([
        Constraint::Length(left),
        Constraint::Fill(1),
        Constraint::Length(right),
    ])
    .areas(main);
    Areas {
        left,
        limits: Rect::ZERO,
        inbox: Rect::ZERO,
        center: terminal,
        terminal,
        right,
        bar,
    }
}

pub fn terminal<T>(f: &mut Frame, area: Rect, term: &Term<T>, focused: bool)
where
    T: alacritty_terminal::event::EventListener,
{
    let content = term.renderable_content();
    let (offset, selected) = (content.display_offset, content.selection);
    let buf = f.buffer_mut();
    for cell in content.display_iter {
        let Some(p) = point_to_viewport(offset, cell.point) else {
            continue;
        };
        let pos = Position::new(area.x + p.column.0 as u16, area.y + p.line as u16);
        if !area.contains(pos) {
            continue;
        }
        let out = &mut buf[pos];
        let mut style = style(cell.fg, cell.bg, cell.flags);
        if selected.is_some_and(|range| range.contains(cell.point)) {
            style = style.add_modifier(Modifier::REVERSED);
        }
        out.set_style(style);
        let spacer = Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER;
        if cell.flags.intersects(spacer) || cell.c.is_control() {
            out.set_symbol(" ");
            continue;
        }
        let mut symbol = String::from(cell.c);
        symbol.extend(cell.zerowidth().into_iter().flatten());
        out.set_symbol(&symbol);
    }
    if focused && content.cursor.shape != CursorShape::Hidden {
        let point = point_to_viewport(offset, content.cursor.point);
        if let Some(p) = point.filter(|p| p.line < usize::from(area.height)) {
            f.set_cursor_position((area.x + p.column.0 as u16, area.y + p.line as u16));
        }
    }
}

fn style(fg: TermColor, bg: TermColor, flags: Flags) -> Style {
    let mut style = Style::reset().fg(color(fg)).bg(color(bg));
    let dim_name = matches!(fg, TermColor::Named(n) if n as usize >= NamedColor::DimBlack as usize
        && n != NamedColor::BrightForeground);
    for (on, modifier) in [
        (flags.contains(Flags::BOLD), Modifier::BOLD),
        (flags.contains(Flags::DIM) || dim_name, Modifier::DIM),
        (flags.contains(Flags::ITALIC), Modifier::ITALIC),
        (
            flags.intersects(Flags::ALL_UNDERLINES),
            Modifier::UNDERLINED,
        ),
        (flags.contains(Flags::INVERSE), Modifier::REVERSED),
        (flags.contains(Flags::HIDDEN), Modifier::HIDDEN),
        (flags.contains(Flags::STRIKEOUT), Modifier::CROSSED_OUT),
    ] {
        if on {
            style = style.add_modifier(modifier);
        }
    }
    style
}

fn color(c: TermColor) -> Color {
    match c {
        TermColor::Spec(rgb) => Color::Rgb(rgb.r, rgb.g, rgb.b),
        TermColor::Indexed(i) => Color::Indexed(i),
        TermColor::Named(n) => match n as usize {
            i @ 0..=15 => Color::Indexed(i as u8),
            i if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&i) => {
                Color::Indexed((i - NamedColor::DimBlack as usize) as u8)
            }
            _ => Color::Reset,
        },
    }
}

/// Position of the buttons in a confirmation popup.
#[derive(Clone, Copy, Default)]
pub struct Buttons {
    pub no: Rect,
    pub yes: Rect,
    /// Between the two, only in some popups.
    pub other: Rect,
}

/// Width of a question popup.
const QUESTION: u16 = 56;

/// A question popup. Without `yes` text there is only a close button.
pub fn confirm(f: &mut Frame, title: &str, text: &str, yes: &str) -> Buttons {
    choose(f, title, text, yes, "")
}

/// Like `confirm`, with a third choice in `other`.
pub fn choose(f: &mut Frame, title: &str, text: &str, yes: &str, other: &str) -> Buttons {
    // Without the borders and a space on both sides.
    let rows = wrap(text, usize::from(QUESTION) - 4).len().max(3) as u16;
    let area = f
        .area()
        .centered(Constraint::Length(QUESTION), Constraint::Length(rows + 4));
    f.render_widget(Clear, area);
    let block = Block::bordered().title(title);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let body = Rect::new(inner.x + 1, inner.y, inner.width.saturating_sub(2), rows);
    let text = Paragraph::new(text).wrap(Wrap { trim: true });
    f.render_widget(text, body.intersection(inner));

    let no = if yes.is_empty() {
        t("[ESC CLOSE]")
    } else {
        t("[ESC CANCEL]")
    };
    let y = inner.y + rows + 1;
    let button = |x: u16, text: &str| Rect::new(x, y, text.len() as u16, 1).intersection(inner);
    let gap = if other.is_empty() {
        0
    } else {
        other.len() as u16 + 2
    };
    let buttons = Buttons {
        no: button(inner.x + 1, no),
        other: button(inner.x + 15, other),
        yes: button(inner.x + 15 + gap, yes),
    };
    f.render_widget(Paragraph::new(no), buttons.no);
    f.render_widget(Paragraph::new(other).bold(), buttons.other);
    f.render_widget(Paragraph::new(yes).red().bold(), buttons.yes);
    buttons
}

/// Height of the box below a stopped session.
pub const ENDED: u16 = 4;

/// Choice box for a stopped session. `yes` reopens, `no` closes.
pub fn ended(f: &mut Frame, area: Rect, name: &str, reopen: bool) -> Buttons {
    let block = Block::bordered().border_style(Color::Yellow);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let text = Rect::new(inner.x + 1, inner.y, inner.width.saturating_sub(1), 1);
    let note = Paragraph::new(say!("Session {} stopped.", name)).bold();
    f.render_widget(note, text.intersection(inner));
    let yes = if reopen { t("[ENTER REOPEN]") } else { "" };
    let no = t("[ESC CLOSE]");
    let mut x = inner.x + 1;
    let mut button = |text: &str| {
        let area = Rect::new(x, inner.y + 1, text.len() as u16, 1).intersection(inner);
        x += if text.is_empty() {
            0
        } else {
            text.len() as u16 + 2
        };
        area
    };
    let buttons = Buttons {
        yes: button(yes),
        no: button(no),
        ..Buttons::default()
    };
    f.render_widget(Paragraph::new(yes).green().bold(), buttons.yes);
    f.render_widget(Paragraph::new(no), buttons.no);
    buttons
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_colors() {
        assert_eq!(color(TermColor::Named(NamedColor::Red)), Color::Indexed(1));
        assert_eq!(
            color(TermColor::Named(NamedColor::DimRed)),
            Color::Indexed(1)
        );
        assert_eq!(
            color(TermColor::Named(NamedColor::Foreground)),
            Color::Reset
        );
        assert_eq!(
            color(TermColor::Named(NamedColor::Background)),
            Color::Reset
        );
    }

    #[test]
    fn panels_always_leave_room_for_terminal() {
        let narrow = Rect::new(0, 0, 60, 20);
        assert_eq!(areas(narrow, Panels::default()).terminal.width, 60);
        let both = Panels {
            left: Some(true),
            right: Some(true),
        };
        assert_eq!(areas(narrow, both).terminal.width, 16);
        assert_eq!(areas(Rect::new(0, 0, 120, 20), both).terminal.width, 60);
        // Without a choice from the user: only open on a wide screen.
        let right = |width| {
            areas(Rect::new(0, 0, width, 20), Panels::default())
                .right
                .width
        };
        assert_eq!((right(119), right(120)), (0, RIGHT));
    }
}
