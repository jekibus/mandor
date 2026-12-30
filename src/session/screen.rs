//! A session's screen content and size.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use alacritty_terminal::event::{Event as TermEvent, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::Processor;
use portable_pty::PtySize;

use super::lock;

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
            TermEvent::ResetTitle => lock(&self.info).title.clear(),
            _ => {}
        }
    }
}

pub struct Screen {
    pub term: Term<Listener>,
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
