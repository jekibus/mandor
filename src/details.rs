//! The `[DETAILS]` tab: what the open session works on, how far it is, and what waits for the user.

mod report;

use std::path::{Path, PathBuf};

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

pub use self::report::{Report, tidy};
use crate::columns::Status;
use crate::run::State;
use crate::text::{clip, wrap};

/// The report always gets at least this many lines. If the column is too short, it scrolls.
const REPORT: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub enum Click {
    /// Its number in the Inbox.
    Proposal(usize),
    /// Worker ID.
    Worker(String),
    Report,
    /// Start or stop this command of this project.
    Run(PathBuf, String),
    /// Show all commands, or only some of them.
    Runs,
    /// Open its tab.
    ShowRun(PathBuf, String),
}

pub struct Row {
    line: Line<'static>,
    /// Written at the right end.
    button: Option<&'static str>,
    /// What a click anywhere on this line does.
    click: Option<Click>,
    /// What a click on only the button does, if that is something else.
    press: Option<Click>,
}

impl From<Line<'static>> for Row {
    fn from(line: Line<'static>) -> Self {
        Self {
            line,
            button: None,
            click: None,
            press: None,
        }
    }
}

/// The parts from top to bottom. Parts without content are left out.
#[derive(Default)]
pub struct Page {
    /// Text width.
    pub width: usize,
    rows: Vec<Row>,
    /// Where the report goes, and its text.
    report: Option<(usize, String)>,
}

impl Page {
    pub fn new(area: Rect) -> Self {
        Self {
            // The border, and a space on both sides.
            width: usize::from(area.width.saturating_sub(3)),
            ..Self::default()
        }
    }

    pub fn line(&mut self, line: impl Into<Line<'static>>) {
        self.rows.push(line.into().into());
    }

    /// Text that may take several lines.
    pub fn text(&mut self, text: &str, style: impl Into<Style>) {
        let style = style.into();
        for text in wrap(text, self.width) {
            self.line(Line::styled(text, style));
        }
    }

    pub fn title(&mut self, text: &str) {
        if !self.rows.is_empty() {
            self.line("");
        }
        self.line(Line::styled(text.to_string(), Style::new().dim()));
    }

    /// The title of a part that can show more or less.
    pub fn fold(&mut self, text: &str, button: &'static str) {
        self.title(text);
        if let Some(row) = self.rows.last_mut() {
            row.button = Some(button);
            row.click = Some(Click::Runs);
        }
    }

    /// `text` with a button behind it. The whole line can be clicked.
    pub fn button(&mut self, text: &str, button: &'static str, click: Click) {
        let room = self.width.saturating_sub(button.len() + 1);
        self.rows.push(Row {
            line: Line::styled(clip(text, room), Color::LightYellow),
            button: Some(button),
            click: Some(click),
            press: None,
        });
    }

    /// A worker of this leader, with its status.
    pub fn worker(&mut self, name: &str, status: &Status, id: String) {
        let text = status.text(self.width / 2);
        let room = self.width.saturating_sub(text.chars().count() + 3);
        let name = format!("{:<room$} ", clip(name, room));
        self.rows.push(Row {
            line: Line::from(vec![
                Span::styled(format!("{} ", status.mark), status.color),
                Span::raw(name),
                Span::styled(text, status.style()),
            ]),
            button: None,
            click: Some(Click::Worker(id)),
            press: None,
        });
    }

    /// A command of a project. The button starts or stops it, and the name opens its tab.
    pub fn run(&mut self, label: &str, state: State, project: &Path, name: &str) {
        let button = match state {
            State::Running => "[STOP]",
            _ => "[START]",
        };
        let style = match state {
            State::Running | State::Ended(0) => Style::new().green(),
            State::Ended(_) => Style::new().red(),
            State::Off | State::Stopped => Style::new().dim(),
        };
        let room = self.width.saturating_sub(button.len() + 3);
        let place = || (project.to_path_buf(), name.to_string());
        self.rows.push(Row {
            line: Line::from(vec![
                Span::styled(format!("{} ", state.mark()), style),
                Span::raw(clip(label, room)),
            ]),
            button: Some(button),
            click: Some(Click::ShowRun(place().0, place().1)),
            press: Some(Click::Run(place().0, place().1)),
        });
    }

    /// The report fills the height that the other parts leave free.
    pub fn report(&mut self, text: &str) {
        self.title("LAST REPORT");
        if let Some(row) = self.rows.last_mut() {
            row.button = Some("[MORE]");
            row.click = Some(Click::Report);
        }
        self.report = Some((self.rows.len(), tidy(text)));
    }

    /// Returns what can be clicked. `first`: the first visible line, kept from going past the end.
    pub fn draw(mut self, f: &mut Frame, area: Rect, first: &mut usize) -> Vec<(Click, Rect)> {
        let block = Block::new()
            .borders(Borders::LEFT | Borders::TOP)
            .title(" DETAILS ");
        let inner = block.inner(area);
        f.render_widget(block, area);
        let height = usize::from(inner.height);
        if let Some((at, text)) = self.report.take() {
            let room = height.saturating_sub(self.rows.len()).max(REPORT);
            let mut lines = wrap(&text, self.width);
            if lines.len() > room {
                lines.truncate(room);
                if let Some(last) = lines.last_mut() {
                    *last = clip(&format!("{last} …"), self.width);
                }
            }
            let lines = lines.into_iter().map(|l| Row::from(Line::from(l)));
            self.rows.splice(at..at, lines);
        }
        *first = (*first).min(self.rows.len().saturating_sub(height));
        let mut hits = Vec::new();
        for (row, y) in self
            .rows
            .into_iter()
            .skip(*first)
            .zip(inner.y..inner.bottom())
        {
            let place = Rect::new(inner.x + 1, y, self.width as u16, 1).intersection(inner);
            f.render_widget(Paragraph::new(row.line), place);
            if let Some(text) = row.button {
                let size = text.len() as u16;
                let x = place.right().saturating_sub(size);
                let button = Rect::new(x, y, size, 1).intersection(place);
                f.render_widget(Paragraph::new(text).style(Style::reset()), button);
                // First, because it lies on the line.
                hits.extend(row.press.map(|c| (c, button)));
            }
            hits.extend(row.click.map(|c| (c, place)));
        }
        hits
    }
}

pub fn at(hits: &[(Click, Rect)], pos: Position) -> Option<Click> {
    let hit = hits.iter().find(|(_, area)| area.contains(pos));
    hit.map(|(click, _)| click.clone())
}
