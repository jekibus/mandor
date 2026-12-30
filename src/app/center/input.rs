//! Keyboard and mouse in the center column.

use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use ratatui::layout::Position;

use crate::app::App;
use crate::desk::{BOTTOM, TOP, Tab};
use crate::forward;
use crate::input;
use crate::tabs::{Button, Click};

impl App {
    pub(in crate::app) fn center_key(&mut self, k: &KeyEvent) {
        match self.desk().and_then(|d| d.focused()) {
            Some(Tab::File(_)) => return self.file_key(k),
            Some(Tab::History(_)) => return self.history_key(k),
            Some(Tab::Term(term)) => return forward::key(&term.session, k),
            _ => {}
        }
        match self.sessions.get_mut(self.active) {
            Some(s) if s.alive() => {
                s.touch();
                forward::key(s, k);
            }
            Some(_) if k.code == KeyCode::Enter => self.reopen(self.active),
            Some(_) if k.code == KeyCode::Esc => self.close_session(self.active),
            _ => {}
        }
    }

    pub(in crate::app) fn center_paste(&mut self, text: &str) {
        match self.desk().and_then(|d| d.focused()) {
            Some(Tab::File(_)) => self.edit_paste(text),
            Some(Tab::History(_)) => {}
            Some(Tab::Term(term)) => forward::paste(&term.session, text),
            _ => {
                if let Some(s) = self.sessions.get(self.active) {
                    forward::paste(s, text);
                }
            }
        }
    }

    /// A drag or release that started in the center column.
    pub(in crate::app) fn holding(&self, kind: MouseEventKind) -> bool {
        let held = matches!(kind, MouseEventKind::Drag(_) | MouseEventKind::Up(_));
        held && (self.center.resizing || self.center.held.is_some())
    }

    pub(in crate::app) fn center_mouse(&mut self, m: MouseEvent) -> bool {
        let pos = Position::new(m.column, m.row);
        let down = matches!(m.kind, MouseEventKind::Down(_));
        if self.holding(m.kind) {
            if self.center.resizing {
                self.center.resizing = !matches!(m.kind, MouseEventKind::Up(_));
                let area = self.areas.center;
                let above = f32::from(m.row.saturating_sub(area.y));
                self.center.share = (above / f32::from(area.height.max(1))).clamp(0.1, 0.9);
                return true;
            }
            let pane = self.center.held.unwrap_or(TOP);
            return self.body_mouse(pane, m);
        }
        let parts = self.parts();
        if down {
            (self.center.held, self.center.resizing) = (None, false);
            let row = parts.iter().position(|p| p.row.contains(pos));
            if let Some(p) = row {
                match self.center.hits[p].at(pos) {
                    Some(click) => self.tab_click(p, click),
                    None => self.center.resizing = p == BOTTOM,
                }
                return true;
            }
        }
        let Some(p) = parts.iter().position(|p| p.body.contains(pos)) else {
            return false;
        };
        if down {
            self.center.held = Some(p);
            self.center.adding = None;
            if let Some(desk) = self.desk() {
                desk.focus = p;
            }
        }
        self.body_mouse(p, m)
    }

    fn body_mouse(&mut self, p: usize, m: MouseEvent) -> bool {
        let pos = Position::new(m.column, m.row);
        let down = matches!(m.kind, MouseEventKind::Down(_));
        let body = self.parts()[p].body;
        let tab = self.desk().and_then(|d| d.panes[p].current());
        match tab {
            Some(Tab::File(_)) => return self.file_mouse(p, &m),
            Some(Tab::History(_)) => return self.history_mouse(p, m.kind, pos),
            Some(Tab::Term(term)) if !body.is_empty() => {
                return forward::mouse(&term.session, m, body) || down;
            }
            Some(Tab::Claude) if !body.is_empty() => {}
            _ => return down,
        }
        match self.sessions.get_mut(self.active) {
            Some(s) if s.alive() => {
                if down {
                    s.touch();
                }
                // A click also moves the typing focus, so the screen is redrawn.
                forward::mouse(s, m, body) || down
            }
            Some(_) if down && self.ended.yes.contains(pos) => {
                self.reopen(self.active);
                true
            }
            Some(_) if down && self.ended.no.contains(pos) => {
                self.close_session(self.active);
                true
            }
            Some(s) => forward::mouse(s, m, body),
            None => false,
        }
    }

    /// Press the right arrow in Claude, which opens the panel with its plan.
    fn show_plan(&mut self) {
        self.show_session(self.active);
        let Some(s) = self.sessions.get_mut(self.active) else {
            return;
        };
        // Checked again, because the screen may have changed since it was drawn.
        if s.alive() && s.screen().has_plan() {
            s.touch();
            s.send(input::key(&KeyCode::Right.into(), s.mode()));
        }
    }

    fn tab_click(&mut self, p: usize, click: Click) {
        let adding = self.center.adding.take();
        let Some(desk) = self.desk() else {
            return;
        };
        match click {
            Click::Tab(i) => {
                desk.panes[p].active = i;
                desk.focus = p;
            }
            Click::Close(i) => self.close_tab(p, i),
            Click::Add if adding == Some(p) => {}
            Click::Add => self.center.adding = Some(p),
            Click::NewFile => self.open_new(p),
            Click::Terminal => self.open_terminal(p),
            Click::History => self.open_history(p),
            Click::Button(Button::Plan) => self.show_plan(),
            Click::Button(Button::Split) => desk.split(),
            Click::Button(Button::Unsplit) => desk.unsplit(),
            Click::Button(Button::Up | Button::Down) => desk.shift(p),
        }
    }
}
