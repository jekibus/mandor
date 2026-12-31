//! Tabs with a file or diff: opening, refreshing, and their input.

use std::path::PathBuf;

use crossterm::event::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};

use super::App;
use crate::desk::{Desk, FileTab, Tab};
use crate::files::{self, Button, Mode, Viewer};

const WHEEL: isize = 3;

fn file_in(desk: &mut Desk, pane: usize) -> Option<&mut FileTab> {
    match desk.panes[pane].current_mut() {
        Some(Tab::File(file)) => Some(file),
        _ => None,
    }
}

impl App {
    pub(super) fn draw_file(
        &mut self,
        f: &mut Frame,
        area: Rect,
        file: &mut FileTab,
        (focused, typing): (bool, bool),
    ) {
        if !file.viewer.doc.untitled && file.timer.start() {
            let id = file.id;
            self.work(file.viewer.loader(), move |app, loaded| {
                let mut files = app.all_files();
                if let Some(file) = files.find(|f| f.id == id) {
                    file.timer.finish();
                    file.viewer.finish(loaded);
                }
            });
        }
        let (key, viewer) = (file.key, &mut file.viewer);
        let painter = match viewer.mode {
            Mode::Full => viewer.doc.painter(&viewer.path),
            _ => None,
        };
        if let Some(painter) = painter {
            self.work(painter, move |app, painted| {
                let file = app.all_files().find(|f| f.key == key);
                if let Some((file, (version, paint))) = file.zip(painted) {
                    file.viewer.doc.editor.painted(version, paint);
                }
            });
        }
        let more = self.neighbors(&file.viewer).is_some();
        file.viewer.focused = focused;
        file.viewer.draw(f, area, more, typing);
    }

    /// Open a file in a tab. Images and PDFs open in their own app instead.
    pub(super) fn open_file(&mut self, path: String, mode: Mode) {
        let diff = mode == Mode::Diff;
        if mode != Mode::Commit
            && files::opens_outside(&path, diff)
            && let Some(place) = self.place()
        {
            match files::regular(&place.dir, &path) {
                Ok(file) => return self.show_outside(place.dir.join(&path), file),
                // Deleted, so only the diff can still say something about it.
                Err(_) if diff => {}
                Err(e) => return self.notice(&e),
            }
        }
        self.open_tab(path, mode);
    }

    /// `name`: its path in the list, which may be a link. A second click does nothing until it is
    /// open, because that can take some seconds from another computer.
    fn show_outside(&mut self, name: PathBuf, file: PathBuf) {
        let Some(open) = self.outside else {
            return;
        };
        if !self.files.opening.insert(name.clone()) {
            return;
        }
        self.work(
            move || open(&file),
            move |app, result| {
                app.files.opening.remove(&name);
                if let Err(e) = result {
                    app.notice(&e);
                }
            },
        );
    }

    /// Go to its tab if it is already open. Typing stays where it is.
    fn open_tab(&mut self, path: String, mode: Mode) {
        let Some(place) = self.place() else {
            return;
        };
        let Some(desk) = self.desk() else {
            return;
        };
        match desk.find(&place, &path) {
            Some((pane, i)) => {
                desk.panes[pane].active = i;
                if let Some(file) = file_in(desk, pane)
                    && file.viewer.mode != mode
                {
                    file.toggle();
                }
            }
            None => {
                let used = desk.find_commit().filter(|_| mode == Mode::Commit);
                let file = FileTab::new(Viewer::new(place, path, mode));
                let tab = Tab::File(Box::new(file));
                match used {
                    Some((pane, i)) => {
                        desk.panes[pane].tabs[i] = tab;
                        desk.panes[pane].active = i;
                    }
                    None => desk.add(tab),
                }
            }
        }
    }

    /// Open a file at a given line.
    pub(super) fn open_line(&mut self, path: String, line: usize) {
        // A line was found in it, so it is text, also in an SVG.
        self.open_tab(path.clone(), Mode::Full);
        let place = self.place();
        if let Some((place, desk)) = place.zip(self.desk())
            && let Some((pane, _)) = desk.find(&place, &path)
            && let Some(file) = file_in(desk, pane)
        {
            file.viewer.doc.go_to(line);
        }
    }

    /// The changed files before and after the open one.
    fn neighbors(&self, viewer: &Viewer) -> Option<(String, String)> {
        if viewer.doc.untitled {
            return None;
        }
        let status = self.files.folders.get(&viewer.place)?.status.as_ref()?;
        let all = &status.changes;
        let at = all.iter().position(|c| c.path == viewer.path)?;
        let path = |i: usize| all[i % all.len()].path.clone();
        (all.len() > 1).then(|| (path(at + all.len() - 1), path(at + 1)))
    }

    fn file_button(&mut self, pane: usize, button: Button) {
        let Some(desk) = self.desk() else {
            return;
        };
        let active = desk.panes[pane].active;
        let Some(file) = file_in(desk, pane) else {
            return;
        };
        match button {
            Button::Close => self.close_tab(pane, active),
            Button::Save => {
                let key = file.key;
                self.save_file(key, false);
            }
            Button::Mode => file.toggle(),
            Button::Previous | Button::Next => {
                let (place, mode) = (file.viewer.place.clone(), file.viewer.mode);
                // Borrowed through a copy, because the list belongs to another part.
                let current = Viewer::new(place.clone(), file.viewer.path.clone(), mode);
                let Some((previous, next)) = self.neighbors(&current) else {
                    return;
                };
                let previous = (button == Button::Previous).then_some(previous);
                let path = previous.unwrap_or(next);
                let Some(desk) = self.desk() else {
                    return;
                };
                // A tab with unsaved text must not get other content.
                let unsaved = file_in(desk, pane).is_some_and(|f| f.viewer.doc.dirty());
                if unsaved || desk.find(&place, &path).is_some() {
                    return self.open_tab(path, mode);
                }
                if let Some(file) = file_in(desk, pane) {
                    *file = FileTab::new(Viewer::new(place, path, mode));
                }
            }
        }
    }

    /// Only called when the file tab has the typing focus.
    pub(super) fn file_key(&mut self, k: &KeyEvent) {
        let Some(desk) = self.desk() else {
            return;
        };
        let pane = desk.focus;
        let Some(file) = file_in(desk, pane) else {
            return;
        };
        if file.viewer.mode == Mode::Full {
            return self.edit_key(pane, k);
        }
        let viewer = &mut file.viewer;
        let page = viewer.page();
        match k.code {
            KeyCode::Up => viewer.scroll(-1),
            KeyCode::Down => viewer.scroll(1),
            KeyCode::PageUp => viewer.scroll(-page),
            KeyCode::PageDown | KeyCode::Char(' ') => viewer.scroll(page),
            KeyCode::Home => viewer.first = 0,
            KeyCode::End => viewer.first = usize::MAX,
            KeyCode::Char('d' | 'D') => self.file_button(pane, Button::Mode),
            KeyCode::Left => self.file_button(pane, Button::Previous),
            KeyCode::Right => self.file_button(pane, Button::Next),
            KeyCode::Esc => self.file_button(pane, Button::Close),
            _ => {}
        }
    }

    pub(super) fn file_mouse(&mut self, pane: usize, m: &MouseEvent) -> bool {
        let pos = Position::new(m.column, m.row);
        let Some(file) = self.desk().and_then(|d| file_in(d, pane)) else {
            return false;
        };
        let button = file.viewer.button(pos);
        if file.viewer.mode == Mode::Full && button.is_none() {
            if file.viewer.doc.loaded() {
                file.viewer.doc.editor.on_mouse(m);
            }
            return !matches!(m.kind, MouseEventKind::Moved);
        }
        match m.kind {
            MouseEventKind::ScrollUp => file.viewer.scroll(-WHEEL),
            MouseEventKind::ScrollDown => file.viewer.scroll(WHEEL),
            MouseEventKind::Down(_) => {
                if let Some(button) = button {
                    self.file_button(pane, button);
                }
            }
            _ => return false,
        }
        true
    }
}
