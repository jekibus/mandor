//! A session's screen content and size.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use alacritty_terminal::event::{Event as TermEvent, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Term, viewport_to_point};
use alacritty_terminal::vte::ansi::Processor;
use portable_pty::PtySize;

use super::lock;
use crate::editor::clipboard;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Size {
    pub rows: u16,
    pub cols: u16,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows.into()
    }
    fn screen_lines(&self) -> usize {
        self.rows.into()
    }
    fn columns(&self) -> usize {
        self.cols.into()
    }
}

impl From<Size> for PtySize {
    fn from(s: Size) -> Self {
        PtySize {
            rows: s.rows,
            cols: s.cols,
            pixel_width: 0,
            pixel_height: 0,
        }
    }
}

pub struct Info {
    pub title: String,
    pub last_output: Instant,
    pub exit: Option<u32>,
}

#[derive(Clone)]
pub struct Listener {
    pub(super) input: Sender<Vec<u8>>,
    pub(super) info: Arc<Mutex<Info>>,
}

impl EventListener for Listener {
    fn send_event(&self, event: TermEvent) {
        match event {
            TermEvent::PtyWrite(text) => drop(self.input.send(text.into_bytes())),
            TermEvent::Title(title) => lock(&self.info).title = title,
            // From programs such as Claude Code. Copying waits for another program, reading does not.
            TermEvent::ClipboardStore(_, text) => {
                drop(thread::spawn(move || clipboard::copy(&text)))
            }
            TermEvent::ResetTitle => lock(&self.info).title.clear(),
            _ => {}
        }
    }
}

pub struct Screen {
    pub term: Term<Listener>,
    /// Where the user started to select text.
    pub(super) anchor: Option<Point>,
    pub(super) parser: Processor,
}

/// State of Claude Code's input box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    Empty,
    /// There is text that has not been sent.
    Draft,
    /// Not visible, for example because a dialog is waiting for an answer.
    Hidden,
}

impl Screen {
    /// Start to select text here. What was selected before no longer is.
    pub fn select_from(&mut self, row: u16, column: u16) {
        self.anchor = Some(self.point(row, column));
        self.term.selection = None;
    }

    /// Select up to and including this place.
    pub fn select_to(&mut self, row: u16, column: u16) {
        let Some(from) = self.anchor else {
            return;
        };
        let to = self.point(row, column);
        let (first, last) = match to < from {
            true => (Side::Right, Side::Left),
            false => (Side::Left, Side::Right),
        };
        let mut selection = Selection::new(SelectionType::Simple, from, first);
        selection.update(to, last);
        self.term.selection = Some(selection);
    }

    /// The selected text, once the button is let go. A line that was only wrapped stays one line.
    pub fn selected(&mut self) -> Option<String> {
        self.anchor.take()?;
        self.term.selection_to_string().filter(|t| !t.is_empty())
    }

    fn point(&self, row: u16, column: u16) -> Point {
        let point = Point::new(row.into(), Column(column.into()));
        viewport_to_point(self.term.grid().display_offset(), point)
    }

    /// The last output as plain text, at most this many bytes. Wrapped lines are joined again.
    pub fn tail(&self, most: usize) -> String {
        let end = Point::new(self.term.bottommost_line(), self.term.last_column());
        let start = Point::new(self.term.topmost_line(), Column(0));
        let text = self.term.bounds_to_string(start, end);
        let text = text.trim_end();
        let mut from = text.len().saturating_sub(most);
        while !text.is_char_boundary(from) {
            from += 1;
        }
        text[from..].trim_start_matches('\n').to_string()
    }

    /// Nothing has been drawn yet.
    pub fn blank(&self) -> bool {
        let mut cells = self.term.renderable_content().display_iter;
        cells.all(|c| c.c.is_whitespace())
    }

    /// Text below the last line, which is the dialog waiting for an answer.
    pub fn dialog(&self) -> Vec<String> {
        let mut rows: Vec<(alacritty_terminal::index::Line, String)> = Vec::new();
        for cell in self.term.renderable_content().display_iter {
            match rows.last_mut() {
                Some((line, text)) if *line == cell.point.line => text.push(cell.c),
                _ => rows.push((cell.point.line, cell.c.into())),
            }
        }
        let rule = |text: &str| text.chars().filter(|c| "─▔".contains(*c)).count() > 20;
        let start = rows.iter().rposition(|(_, text)| rule(text));
        let rows = rows.into_iter().skip(start.map_or(0, |i| i + 1));
        let rows = rows.map(|(_, text)| text.trim_end().to_string());
        rows.filter(|text| !text.trim().is_empty()).collect()
    }

    /// Typed text goes to a panel next to the chat, such as the one with the plan.
    pub fn in_panel(&self) -> bool {
        let mut text = String::new();
        for cell in self.term.renderable_content().display_iter {
            text.push(cell.c);
        }
        text.contains("esc to go back")
    }

    /// Claude Code has a plan whose panel is closed. The right arrow opens it, but only from an
    /// empty input box: in a dialog or a text it means something else.
    pub fn has_plan(&self) -> bool {
        let footer = self.dialog().pop();
        footer.is_some_and(|text| text.contains("→ for plan")) && self.input() == Input::Empty
    }

    /// Recognised by the last "❯" line. In the input box that mark is followed by a special space
    /// (U+00A0), while in dialogs it is followed by a normal space. Placeholder text is dimmed.
    pub fn input(&self) -> Input {
        let mut state = Input::Hidden;
        let mut line = None;
        let mut text = Vec::new();
        let mut check = |text: &[(char, bool)]| {
            let mut cells = text.iter().skip_while(|(c, _)| *c == ' ');
            if cells.next().is_some_and(|(c, _)| *c == '❯') {
                let written = |(c, dim): &(char, bool)| !c.is_whitespace() && !dim;
                state = match cells.next() {
                    Some(('\u{a0}', _)) if cells.any(written) => Input::Draft,
                    Some(('\u{a0}', _)) => Input::Empty,
                    _ => Input::Hidden,
                };
            }
        };
        for cell in self.term.renderable_content().display_iter {
            if line != Some(cell.point.line) {
                check(&text);
                text.clear();
                line = Some(cell.point.line);
            }
            text.push((cell.c, cell.flags.contains(Flags::DIM)));
        }
        check(&text);
        state
    }
}
