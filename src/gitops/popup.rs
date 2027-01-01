//! Confirmations, branch or tag names, and commit messages.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Constraint, Position, Rect};
use ratatui::style::Stylize;
use ratatui::text::Line;
use ratatui::widgets::{Block, Borders, Clear, Paragraph};

use super::menu::{Item, Menu};
use super::{Op, Plan};
use crate::editor::{Editor, Outcome};
use crate::language::{say, t};
use crate::view::{self, Buttons};

const WIDTH: u16 = 72;
const MESSAGE: u16 = 7;

pub enum Kind {
    Menu(Menu),
    Confirm(Plan, Op),
    /// Name for a branch or tag at this commit.
    Name {
        tag: bool,
        id: String,
        typed: String,
    },
    /// The checked files. `merging`: the message may be empty.
    Commit {
        paths: Vec<String>,
        text: Box<Editor>,
        merging: bool,
    },
}

pub struct GitPopup {
    pub dir: PathBuf,
    pub kind: Kind,
    buttons: Buttons,
}

pub enum Answer {
    Stay,
    Close,
    Pick(Item),
    /// Already approved.
    Run(Op),
}

impl GitPopup {
    pub fn new(dir: PathBuf, kind: Kind) -> Self {
        Self {
            dir,
            kind,
            buttons: Buttons::default(),
        }
    }

    /// The commit message being written.
    pub fn message(&self) -> Option<String> {
        match &self.kind {
            Kind::Commit { text, .. } => Some(text.text.whole()),
            _ => None,
        }
    }

    fn yes(&self) -> Answer {
        match &self.kind {
            Kind::Menu(_) => Answer::Stay,
            Kind::Confirm(_, op) => Answer::Run(op.clone()),
            Kind::Name { typed, .. } if typed.trim().is_empty() => Answer::Stay,
            Kind::Name { tag, id, typed } => {
                let (name, id) = (typed.trim().to_string(), id.clone());
                Answer::Run(if *tag {
                    Op::Tag(name, id)
                } else {
                    Op::Branch(name, id)
                })
            }
            Kind::Commit {
                paths,
                text,
                merging,
            } => {
                let message = text.text.whole();
                match message.trim().is_empty() && !merging {
                    true => Answer::Stay,
                    false => Answer::Run(Op::Commit(paths.clone(), message)),
                }
            }
        }
    }

    pub fn paste(&mut self, new: &str) {
        match &mut self.kind {
            Kind::Name { typed, .. } => {
                typed.extend(new.trim().chars().filter(|c| !c.is_control()));
            }
            Kind::Commit { text, .. } => text.paste(new),
            _ => {}
        }
    }

    pub fn on_key(&mut self, k: &KeyEvent) -> Answer {
        if let Kind::Menu(menu) = &mut self.kind {
            return picked(menu.on_key(k));
        }
        let plain = (k.modifiers - KeyModifiers::SHIFT).is_empty();
        match (&mut self.kind, k.code) {
            (_, KeyCode::Esc) => return Answer::Close,
            (Kind::Confirm(..), KeyCode::Char('y' | 'Y')) => return self.yes(),
            (Kind::Confirm(..), KeyCode::Char('n' | 'N')) => return Answer::Close,
            (Kind::Name { .. }, KeyCode::Enter) => return self.yes(),
            (Kind::Name { typed, .. }, KeyCode::Backspace) => {
                typed.pop();
            }
            (Kind::Name { typed, .. }, KeyCode::Char(c)) if plain => typed.push(c),
            (Kind::Commit { text, .. }, _) => {
                if text.on_key(k) == Outcome::Save {
                    return self.yes();
                }
            }
            _ => {}
        }
        Answer::Stay
    }

    pub fn on_mouse(&mut self, m: &MouseEvent) -> Answer {
        let pos = Position::new(m.column, m.row);
        let down = matches!(m.kind, MouseEventKind::Down(_));
        match &mut self.kind {
            Kind::Menu(menu) => match m.kind {
                MouseEventKind::Down(_) => return picked(menu.click(pos)),
                MouseEventKind::ScrollUp => menu.scroll(false),
                MouseEventKind::ScrollDown => menu.scroll(true),
                _ => {}
            },
            _ if down && self.buttons.yes.contains(pos) => return self.yes(),
            _ if down && self.buttons.no.contains(pos) => return Answer::Close,
            Kind::Commit { text, .. } => text.on_mouse(m),
            _ => {}
        }
        Answer::Stay
    }

    pub fn draw(&mut self, f: &mut Frame) {
        let (title, yes, height) = match &mut self.kind {
            Kind::Menu(menu) => return menu.draw(f),
            Kind::Confirm(plan, _) => {
                self.buttons = view::confirm(f, &plan.title, &plan.text, plan.button);
                return;
            }
            Kind::Name { tag: true, id, .. } => {
                (say!(" New tag at {} ", id), t("[ENTER CREATE]"), 1)
            }
            Kind::Name { id, .. } => (say!(" New branch at {} ", id), t("[ENTER CREATE]"), 1),
            Kind::Commit { merging: true, .. } => {
                (t(" Finish the merge ").into(), t("[^S COMMIT]"), MESSAGE)
            }
            Kind::Commit { paths, .. } => {
                let files = if paths.len() == 1 {
                    t("file")
                } else {
                    t("files")
                };
                (
                    say!(" Commit {} {} ", paths.len(), files),
                    t("[^S COMMIT]"),
                    MESSAGE,
                )
            }
        };
        let size = (Constraint::Length(WIDTH), Constraint::Length(height + 4));
        let area = f.area().centered(size.0, size.1);
        f.render_widget(Clear, area);
        let block = Block::bordered().title(title);
        let inner = block.inner(area);
        f.render_widget(block, area);
        let body = Rect { height, ..inner }.intersection(inner);
        match &mut self.kind {
            Kind::Name { typed, .. } => {
                f.render_widget(Paragraph::new(say!(" Name: {}", typed)), body);
                let x = body.x + 7 + Line::from(typed.as_str()).width() as u16;
                f.set_cursor_position((x.min(body.right()), body.y));
            }
            Kind::Commit { text, merging, .. } => {
                text.draw(f, body, true);
                if text.text.is_empty() {
                    let hint = match merging {
                        true => t("Leave empty to use the message from git."),
                        false => t("Title on the first line, then an empty line and details."),
                    };
                    let place = Rect {
                        x: body.x + 5,
                        width: body.width.saturating_sub(5),
                        height: 1,
                        ..body
                    };
                    f.render_widget(Paragraph::new(hint).dim(), place);
                }
            }
            _ => {}
        }
        let y = body.bottom();
        let line = Rect {
            y,
            height: 1,
            ..inner
        }
        .intersection(inner);
        f.render_widget(Block::new().borders(Borders::TOP).dim(), line);
        let button =
            |x: u16, text: &str| Rect::new(x, y + 1, text.len() as u16, 1).intersection(inner);
        let no = t("[ESC CANCEL]");
        self.buttons.yes = button(inner.x + 1, yes);
        self.buttons.no = button(self.buttons.yes.right() + 2, no);
        f.render_widget(Paragraph::new(yes), self.buttons.yes);
        f.render_widget(Paragraph::new(no), self.buttons.no);
    }
}

fn picked(choice: Option<Option<Item>>) -> Answer {
    match choice {
        None => Answer::Stay,
        Some(None) => Answer::Close,
        Some(Some(item)) => Answer::Pick(item),
    }
}
