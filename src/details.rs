//! The `[DETAILS]` tab: what the open session works on, how far it is, and what waits for the user.

mod report;

use std::path::{Path, PathBuf};

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

pub use self::report::{Report, tidy};
use crate::columns::Status;
use crate::language::t;
use crate::run::{Run, State};
use crate::text::{clip, wrap};

/// The report always gets at least this many lines. If the column is too short, it scrolls.
const REPORT: usize = 5;
const DELETE: &str = "[DEL]";

#[derive(Clone, Debug, PartialEq)]
pub enum Click {
    /// Its number in the Inbox.
    Proposal(usize),
    /// Worker ID.
    Worker(String),
    Report,
    /// Start or stop this command of this project.
    Run(PathBuf, String),
    /// Remove this command.
    DeleteRun(PathBuf, String),
    /// Give this leader another name.
    Rename,
    /// Move this session to another account.
    Account,
    /// Choose the accounts for workers of this leader.
    Allowed,
    /// Show all commands, or only some of them.
    Runs,
    /// Open its tab.
    ShowRun(PathBuf, String),
}

pub struct Row {
    line: Line<'static>,
    /// Written at the right end, the last one first. With what a click on only that button does, if
    /// that is something else.
    buttons: Vec<(&'static str, Option<Click>)>,
    /// What a click anywhere on this line does.
    click: Option<Click>,
}

impl From<Line<'static>> for Row {
    fn from(line: Line<'static>) -> Self {
        Self {
            line,
            buttons: Vec::new(),
            click: None,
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

    /// The name of a leader, with a button on its first line.
    pub fn name(&mut self, text: &str, button: &'static str, click: Click) {
        let first = self.rows.len();
        for text in wrap(text, self.width.saturating_sub(button.len() + 1)) {
            self.line(Line::styled(text, Style::new().bold()));
        }
        if let Some(row) = self.rows.get_mut(first) {
            row.buttons = vec![(button, Some(click))];
        }
    }

    pub fn title(&mut self, text: &str) {
        if !self.rows.is_empty() {
            self.line("");
        }
        self.line(Line::styled(text.to_string(), Style::new().dim()));
    }

    /// The title of a part, with a button.
    pub fn head(&mut self, text: &str, button: &'static str, click: Click) {
        self.title(text);
        if let Some(row) = self.rows.last_mut() {
            row.buttons = vec![(button, None)];
            row.click = Some(click);
        }
    }

    /// A project of a leader, and the accounts its workers may use.
    pub fn project(&mut self, name: &str, accounts: &str) {
        let name = clip(name, self.width * 2 / 3);
        let room = self.width.saturating_sub(name.chars().count() + 1);
        let accounts = clip(accounts, room);
        self.line(vec![Span::raw(name), format!(" {accounts:>room$}").dim()]);
    }

    /// `text` with a button behind it. The whole line can be clicked.
    pub fn button(&mut self, text: &str, button: &'static str, click: Click) {
        let room = self.width.saturating_sub(button.len() + 1);
        self.rows.push(Row {
            line: Line::styled(clip(text, room), Color::LightYellow),
            buttons: vec![(button, None)],
            click: Some(click),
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
            buttons: Vec::new(),
            click: Some(Click::Worker(id)),
        });
    }

    /// The project of the commands below it.
    pub fn group(&mut self, name: &str) {
        self.line(Line::styled(clip(name, self.width), Color::Cyan));
    }

    /// A command of a project. The first button starts or stops it, and the name opens its tab.
    pub fn run(&mut self, run: &Run, state: State, project: &Path) {
        let button = match (state, run.service) {
            (State::Running, _) => t("[STOP]"),
            (_, true) => t("[START]"),
            (_, false) => t("[RUN]"),
        };
        let style = match state {
            State::Running | State::Ended(0) => Style::new().green(),
            State::Ended(_) => Style::new().red(),
            State::Off | State::Stopped => Style::new().dim(),
        };
        let place = || (project.to_path_buf(), run.name.clone());
        let mut buttons = vec![(button, Some(Click::Run(place().0, place().1)))];
        if state != State::Running {
            let delete = Click::DeleteRun(place().0, place().1);
            buttons.insert(0, (t(DELETE), Some(delete)));
        }
        let used: usize = buttons.iter().map(|(text, _)| text.len() + 1).sum();
        let room = self.width.saturating_sub(used + 2);
        let mark = Span::styled(format!("{} ", state.mark()), style);
        let mut row = Row {
            line: Line::from(vec![mark, Span::raw(run.name.clone())]),
            buttons: Vec::new(),
            click: Some(Click::ShowRun(place().0, place().1)),
        };
        // Often only the end of a long name differs, so its buttons go below it.
        if run.name.chars().count() > room {
            self.rows.push(row);
            row = Row::from(Line::default());
        }
        row.buttons = buttons;
        self.rows.push(row);
    }

    /// The report fills the height that the other parts leave free.
    pub fn report(&mut self, text: &str) {
        self.head(t("LAST REPORT"), t("[MORE]"), Click::Report);
        self.report = Some((self.rows.len(), tidy(text)));
    }

    /// Returns what can be clicked. `first`: the first visible line, kept from going past the end.
    pub fn draw(mut self, f: &mut Frame, area: Rect, first: &mut usize) -> Vec<(Click, Rect)> {
        let block = Block::new()
            .borders(Borders::LEFT | Borders::TOP)
            .title(t(" DETAILS "));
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
            let mut right = place.right();
            for (text, press) in row.buttons {
                let size = text.len() as u16;
                let x = right.saturating_sub(size);
                let button = Rect::new(x, y, size, 1).intersection(place);
                let style = match text == t(DELETE) {
                    true => Style::reset().light_red(),
                    false => Style::reset(),
                };
                f.render_widget(Paragraph::new(text).style(style), button);
                right = x.saturating_sub(1);
                // First, because it lies on the line.
                hits.extend(press.map(|c| (c, button)));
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
