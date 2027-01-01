//! Popup to move a leader or worker to another account, and the workers of a leader with it.

use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::language::{say, t};
use crate::limits::{Usage, numbers};
use crate::store::Worker;
use crate::text::{clip, wrap};

const WIDTH: u16 = 66;
/// The most workers listed by name.
const NAMES: usize = 5;

/// A session that can move. A leader has no worker name.
pub struct Item {
    pub worker: Worker,
    pub name: String,
    pub status: String,
    /// The account it uses now.
    pub now: String,
    /// Accounts it may use.
    pub allowed: Vec<String>,
    /// It is open, so it opens again on the other account.
    pub open: bool,
    /// Working or asking something, so it has to be told to go on.
    pub halfway: bool,
    /// Text in its input box that is not sent yet.
    pub draft: bool,
}

pub struct Account {
    pub name: String,
    pub usage: Usage,
    /// What the user should know before picking it.
    pub warnings: Vec<String>,
}

pub enum Answer {
    Stay,
    Close,
    Move,
}

enum Press {
    Pick(usize),
    Workers,
    Move,
    Close,
}

pub struct AccountPopup {
    /// The open session, then its workers.
    items: Vec<Item>,
    accounts: Vec<Account>,
    picked: usize,
    /// Move the workers too.
    all: bool,
    hits: Vec<(Press, Rect)>,
}

impl AccountPopup {
    pub fn new(items: Vec<Item>, accounts: Vec<Account>, picked: usize) -> Self {
        Self {
            items,
            accounts,
            picked,
            all: true,
            hits: Vec::new(),
        }
    }

    fn target(&self) -> &str {
        self.accounts.get(self.picked).map_or("", |a| &a.name)
    }

    /// Why this one stays where it is.
    fn stays(&self, item: &Item) -> Option<&'static str> {
        let to = self.target();
        if item.now == to {
            return Some(t("already there"));
        }
        let may = item.allowed.iter().any(|a| a == to);
        (!may).then_some(t("not checked for its project"))
    }

    fn chosen(&self) -> impl Iterator<Item = &Item> {
        let count = if self.all { self.items.len() } else { 1 };
        let all = self.items.iter().take(count);
        all.filter(|i| self.stays(i).is_none())
    }

    /// What moves, in order: to which account is in `Worker::account`.
    pub fn moves(&self) -> Vec<Worker> {
        let to = |i: &Item| Worker {
            account: self.target().into(),
            ..i.worker.clone()
        };
        self.chosen().map(to).collect()
    }

    fn step(&mut self, down: bool) {
        self.picked = match down {
            true => (self.picked + 1).min(self.accounts.len().saturating_sub(1)),
            false => self.picked.saturating_sub(1),
        };
    }

    pub fn on_key(&mut self, k: &KeyEvent) -> Answer {
        match k.code {
            KeyCode::Esc | KeyCode::Char('n' | 'N') => return Answer::Close,
            KeyCode::Char('y' | 'Y') => return Answer::Move,
            KeyCode::Char(' ') => self.all = !self.all,
            KeyCode::Up => self.step(false),
            KeyCode::Down => self.step(true),
            _ => {}
        }
        Answer::Stay
    }

    pub fn on_mouse(&mut self, m: &MouseEvent) -> Answer {
        let pos = Position::new(m.column, m.row);
        if !matches!(m.kind, MouseEventKind::Down(_)) {
            return Answer::Stay;
        }
        let hit = self.hits.iter().find(|(_, area)| area.contains(pos));
        match hit.map(|(press, _)| press) {
            Some(Press::Pick(i)) => self.picked = *i,
            Some(Press::Workers) => self.all = !self.all,
            Some(Press::Move) => return Answer::Move,
            Some(Press::Close) => return Answer::Close,
            None => {}
        }
        Answer::Stay
    }

    fn notes(&self) -> Vec<(String, Style)> {
        let warn = Style::new().fg(Color::LightYellow);
        let account = self.accounts.get(self.picked);
        let warnings = account.map_or(&[][..], |a| &a.warnings);
        let mut notes: Vec<_> = warnings.iter().map(|w| (w.clone(), warn)).collect();
        if let Some(why) = self.items.first().and_then(|i| self.stays(i)) {
            notes.push((say!("{} stays: {}.", self.items[0].name, why), warn));
        }
        let count = |is: fn(&&Item) -> bool| self.chosen().filter(is).count();
        let halfway = count(|i| i.open && i.halfway);
        if halfway > 0 {
            let text = say!("!! Stopped halfway, then asked to continue: {}.", halfway);
            notes.push((text, warn));
        }
        if count(|i| i.open && i.draft) > 0 {
            notes.push((t("!! Unsent text in an input box is lost.").into(), warn));
        }
        if count(|i| i.open) > 0 {
            let text = t(
                "Claude then asks on each screen: pick \"Copy to ... and continue\", not \
Exit. A long conversation uses much of the new limit.",
            );
            notes.push((text.into(), Style::new().dim()));
        }
        notes
    }

    pub fn draw(&mut self, f: &mut Frame) {
        let Some(main) = self.items.first() else {
            return;
        };
        let room = usize::from(WIDTH) - 4;
        let mut lines: Vec<(Line, Option<Press>)> = vec![
            (say!("{} now uses {}", main.name, main.now).into(), None),
            (Line::default(), None),
        ];
        for (i, account) in self.accounts.iter().enumerate() {
            let on = i == self.picked;
            let mark = if on { "(•)" } else { "( )" };
            let style = match on {
                true => Style::new().fg(Color::LightCyan).bold(),
                false => Style::new(),
            };
            let name = format!("{mark} {:<12}", clip(&account.name, 11));
            let mut line = vec![Span::styled(name, style)];
            line.extend(numbers(&account.usage));
            if account.name == main.now {
                line.push(Span::raw(t("  now")).dim());
            }
            lines.push((line.into(), Some(Press::Pick(i))));
        }
        let workers = &self.items[1..];
        if !workers.is_empty() {
            let mark = if self.all { "[x]" } else { "[ ]" };
            let text = say!("{} Also move its workers ({})", mark, workers.len());
            lines.push((Line::default(), None));
            lines.push((text.into(), Some(Press::Workers)));
        }
        for item in workers.iter().take(NAMES) {
            let why = self.stays(item).unwrap_or(&item.status);
            let text = format!("    {:<28} {why}", clip(&item.name, 28));
            let line = Line::from(clip(&text, room));
            let moves = self.all && self.stays(item).is_none();
            lines.push((if moves { line } else { line.dim() }, None));
        }
        if workers.len() > NAMES {
            let text = say!("    and {} more", workers.len() - NAMES);
            lines.push((Line::from(text).dim(), None));
        }
        lines.push((Line::default(), None));
        for (text, style) in self.notes() {
            let all = wrap(&text, room).into_iter();
            lines.extend(all.map(|text| (Line::styled(text, style), None)));
        }

        let height = lines.len() as u16 + 4;
        let area = f
            .area()
            .centered(Constraint::Length(WIDTH), Constraint::Length(height));
        f.render_widget(Clear, area);
        let block = Block::bordered().title(t(" Move to another account "));
        let inner = block.inner(area);
        f.render_widget(block, area);
        self.hits.clear();
        // The buttons stay visible on a short screen.
        let bottom = inner.bottom().saturating_sub(1);
        for ((line, press), y) in lines.into_iter().zip(inner.y..bottom) {
            let place = Rect::new(inner.x + 1, y, room as u16, 1).intersection(inner);
            f.render_widget(line, place);
            self.hits.extend(press.map(|p| (p, place)));
        }
        let count = self.chosen().count();
        let (yes, style) = match count {
            0 => (t("[Y MOVE]").to_string(), Style::new().dim()),
            1 => (t("[Y MOVE]").to_string(), Style::new().green().bold()),
            n => (say!("[Y MOVE {}]", n), Style::new().green().bold()),
        };
        let buttons = [
            (Press::Close, t("[ESC CANCEL]").to_string(), Style::new()),
            (Press::Move, yes, style),
        ];
        let mut x = inner.x + 1;
        for (press, text, style) in buttons {
            let place = Rect::new(x, bottom, text.len() as u16, 1).intersection(inner);
            x += text.len() as u16 + 2;
            f.render_widget(Paragraph::new(text).style(style), place);
            self.hits.push((press, place));
        }
    }
}
