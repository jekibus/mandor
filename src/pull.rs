//! Popup for a new PR: the branches, a summary, the title, and the text.

mod draw;

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::editor::{Editor, Outcome};
use crate::github::{Branches, Compare, NewPr};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Field {
    From,
    To,
    Title,
    Body,
    Draft,
}

const ORDER: [Field; 5] = [
    Field::From,
    Field::To,
    Field::Title,
    Field::Body,
    Field::Draft,
];

pub enum Stage {
    Loading,
    Form,
    Sending,
    /// Title and message of the result.
    Done(&'static str, String),
}

pub enum Found {
    Checking,
    Ready(Compare),
    /// Why a PR is not possible.
    No(String),
}

pub enum Answer {
    Stay,
    Close,
    /// Pick another branch for this side.
    Pick(Field),
    Create,
}

pub struct PullPopup {
    pub project: PathBuf,
    pub stage: Stage,
    pub branches: Branches,
    pub found: Found,
    /// The side whose branch is being picked.
    pub picking: Field,
    title: Editor,
    body: Editor,
    /// What Mandor filled in. Text the user changed is never replaced.
    filled: (String, String),
    draft: bool,
    focus: Field,
    fields: Vec<(Field, Rect)>,
    create: Rect,
    close: Rect,
}

impl PullPopup {
    pub fn new(project: PathBuf) -> Self {
        let editor = || {
            let mut editor = Editor::default();
            editor.plain = true;
            editor
        };
        Self {
            project,
            stage: Stage::Loading,
            branches: Branches::default(),
            found: Found::Checking,
            picking: Field::From,
            title: editor(),
            body: editor(),
            filled: Default::default(),
            draft: false,
            focus: Field::Title,
            fields: Vec::new(),
            create: Rect::ZERO,
            close: Rect::ZERO,
        }
    }

    pub fn picked(&mut self, name: String) {
        match self.picking {
            Field::From => self.branches.from = name,
            _ => self.branches.to = name,
        }
        // What the user types next goes into the title, not nowhere.
        self.focus = Field::Title;
    }

    pub fn compared(&mut self, found: Found) {
        if let Found::Ready(new) = &found {
            let fill = |editor: &mut Editor, old: &mut String, new: &str| {
                if editor.text.whole() == *old {
                    editor.reload(new);
                    *old = new.into();
                }
            };
            fill(&mut self.title, &mut self.filled.0, &new.title);
            fill(&mut self.body, &mut self.filled.1, &new.body);
        }
        self.found = found;
    }

    /// What to create, if everything is there.
    pub fn ready(&self) -> Option<(NewPr, Compare)> {
        let (Stage::Form, Found::Ready(compare)) = (&self.stage, &self.found) else {
            return None;
        };
        let title = self.title.text.whole().trim().to_string();
        let pr = NewPr {
            from: self.branches.from.clone(),
            to: self.branches.to.clone(),
            title,
            body: self.body.text.whole(),
            draft: self.draft,
        };
        (!pr.title.is_empty()).then(|| (pr, compare.clone()))
    }

    /// The field being typed in, while the form is shown.
    fn editor(&mut self) -> Option<&mut Editor> {
        match (&self.stage, self.focus) {
            (Stage::Form, Field::Title) => Some(&mut self.title),
            (Stage::Form, Field::Body) => Some(&mut self.body),
            _ => None,
        }
    }

    /// A title has only one line.
    fn join_title(&mut self) {
        if self.title.text.lines.len() > 1 {
            let text = self.title.text.lines.join(" ");
            self.title.reload(text.trim());
            self.title.cursor = self.title.text.end();
        }
    }

    pub fn paste(&mut self, text: &str) {
        if let Some(editor) = self.editor() {
            editor.paste(text);
            self.join_title();
        }
    }

    fn step(&mut self, by: usize) {
        let at = ORDER.iter().position(|f| *f == self.focus).unwrap_or(0);
        self.focus = ORDER[(at + by) % ORDER.len()];
    }

    fn press(&mut self, field: Field) -> Answer {
        self.focus = field;
        match field {
            Field::From | Field::To => return Answer::Pick(field),
            Field::Draft => self.draft = !self.draft,
            Field::Title | Field::Body => {}
        }
        Answer::Stay
    }

    pub fn on_key(&mut self, k: &KeyEvent) -> Answer {
        if k.code == KeyCode::Esc {
            return Answer::Close;
        }
        if !matches!(self.stage, Stage::Form) {
            return Answer::Stay;
        }
        let control = KeyModifiers::CONTROL | KeyModifiers::SUPER;
        match (k.code, self.focus) {
            (KeyCode::Char('s' | 'S'), _) if k.modifiers.intersects(control) => {
                return Answer::Create;
            }
            (KeyCode::Tab, _) => self.step(1),
            (KeyCode::BackTab, _) => self.step(ORDER.len() - 1),
            (KeyCode::Enter, Field::Title) => self.focus = Field::Body,
            (_, Field::Title | Field::Body) => {
                let saved = self.editor().map(|e| e.on_key(k)) == Some(Outcome::Save);
                self.join_title();
                if saved {
                    return Answer::Create;
                }
            }
            (KeyCode::Enter | KeyCode::Char(' '), field) => return self.press(field),
            (KeyCode::Up, _) => self.step(ORDER.len() - 1),
            (KeyCode::Down, _) => self.step(1),
            _ => {}
        }
        Answer::Stay
    }

    pub fn on_mouse(&mut self, m: &MouseEvent) -> Answer {
        let pos = Position::new(m.column, m.row);
        if matches!(m.kind, MouseEventKind::Down(_)) {
            if self.close.contains(pos) {
                return Answer::Close;
            }
            if !matches!(self.stage, Stage::Form) {
                return Answer::Stay;
            }
            if self.create.contains(pos) {
                return Answer::Create;
            }
            let hit = self.fields.iter().find(|(_, area)| area.contains(pos));
            let Some(field) = hit.map(|(field, _)| *field) else {
                return Answer::Stay;
            };
            if let Answer::Pick(field) = self.press(field) {
                return Answer::Pick(field);
            }
        }
        if let Some(editor) = self.editor() {
            editor.on_mouse(m);
        }
        Answer::Stay
    }
}
