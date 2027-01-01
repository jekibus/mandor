//! Editing, saving, and closing files in tabs.

use anyhow::{Result, anyhow};
use crossterm::event::KeyEvent;

use super::{App, Popup};
use crate::desk::{BOTTOM, Desk, FileTab, Tab};
use crate::editor::Outcome;
use crate::editor::ask::{Ask, Choice, Kind};
use crate::files::{Doc, Mode, Viewer, read_bytes, save};
use crate::language;

impl App {
    /// A new file without a name. Until the view is split, always below Claude.
    pub(super) fn open_new(&mut self, pane: usize) {
        let Some((place, desk)) = self.place().zip(self.desk()) else {
            return;
        };
        let pane = if desk.split { pane } else { BOTTOM };
        let mut viewer = Viewer::new(place, desk.untitled_name(), Mode::Full);
        viewer.doc = Doc::untitled();
        desk.add_to(pane, Tab::File(Box::new(FileTab::new(viewer))));
        desk.focus = pane;
    }

    fn file_by_key(&mut self, key: u64) -> Option<&mut FileTab> {
        self.all_files().find(|f| f.key == key)
    }

    fn close_file(&mut self, key: u64) {
        for desk in self.center.desks.values_mut() {
            if let Some((pane, i)) = desk.find_key(key) {
                desk.close(pane, i);
            }
        }
    }

    /// Keys while a file is being edited.
    pub(super) fn edit_key(&mut self, pane: usize, k: &KeyEvent) {
        let Some(desk) = self.desk() else {
            return;
        };
        let active = desk.panes[pane].active;
        let Some(Tab::File(file)) = desk.panes[pane].current_mut() else {
            return;
        };
        let (key, doc) = (file.key, &mut file.viewer.doc);
        if !doc.loaded() {
            return;
        }
        let outcome = doc.editor.on_key(k);
        match outcome {
            Outcome::Stay => self.check_refused(key),
            Outcome::Save => self.save_file(key, false),
            Outcome::New => self.open_new(pane),
            Outcome::Close => self.close_tab(pane, active),
        }
    }

    pub(super) fn edit_paste(&mut self, text: &str) {
        let Some(Tab::File(file)) = self.desk().and_then(Desk::focused) else {
            return;
        };
        if file.viewer.mode == Mode::Full && file.viewer.doc.loaded() {
            file.viewer.doc.editor.paste(text);
            let key = file.key;
            self.check_refused(key);
        }
    }

    fn check_refused(&mut self, key: u64) {
        let file = self.file_by_key(key);
        let refused = file.is_some_and(|f| std::mem::take(&mut f.viewer.doc.editor.refused));
        if refused {
            self.notice(&anyhow!("This file is not UTF-8 text, so it is read only."));
        }
    }

    pub(super) fn save_file(&mut self, key: u64, closing: bool) {
        self.save_over(key, closing, false);
    }

    /// `force`: the user agreed to overwrite the changes on disk.
    fn save_over(&mut self, key: u64, closing: bool, force: bool) {
        let Some(file) = self.file_by_key(key) else {
            return;
        };
        let viewer = &mut file.viewer;
        let (place, path, doc) = (&viewer.place, &viewer.path, &mut viewer.doc);
        if doc.untitled {
            let ask = Ask::new(key, Kind::Name(place.dir.clone()), path, closing);
            return self.popups.push(Popup::Ask(Box::new(ask)));
        }
        if doc.dirty() {
            let text = doc.text();
            let base = (!force).then(|| doc.base().unwrap_or_default());
            match save::save(place, path, &text, base) {
                Ok(true) => {}
                Ok(false) => {
                    let name = path.rsplit('/').next().unwrap_or_default();
                    let ask = Ask::new(key, Kind::Changed, name, closing);
                    return self.popups.push(Popup::Ask(Box::new(ask)));
                }
                Err(e) => return self.notice(&e),
            }
            doc.stored(&text);
            self.refresh_folders();
        }
        if closing {
            self.close_file(key);
        }
    }

    /// Drop the user's text and use what is on disk.
    fn reload_file(&mut self, key: u64) {
        let Some(file) = self.file_by_key(key) else {
            return;
        };
        let viewer = &mut file.viewer;
        match read_bytes(&viewer.place.dir, &viewer.path) {
            Ok(bytes) => viewer.doc.load(save::hash(&bytes), &bytes),
            // For example when it was deleted: the user's text is all that is left.
            Err(e) => self.notice(&e),
        }
    }

    fn save_as(&mut self, key: u64, typed: &str) -> Result<()> {
        let home = self.store.home().to_path_buf();
        let Some(file) = self.file_by_key(key) else {
            return Ok(());
        };
        let (place, path) = save::locate(&file.viewer.place, &home, typed)?;
        let text = file.viewer.doc.text();
        save::create(&place, &path, &text)?;
        file.viewer.doc.stored(&text);
        (file.viewer.place, file.viewer.path) = (place, path);
        self.refresh_folders();
        Ok(())
    }

    pub(super) fn ask_close(&mut self, key: u64) {
        if let Some(file) = self.file_by_key(key) {
            let name = file.viewer.path.rsplit('/').next().unwrap_or_default();
            let ask = Ask::new(key, Kind::Close, name, true);
            self.popups.push(Popup::Ask(Box::new(ask)));
        }
    }

    pub(super) fn answered(&mut self, choice: Option<Choice>) {
        let (Some(choice), Some(Popup::Ask(ask))) = (choice, self.popups.last()) else {
            return;
        };
        let (key, closing, typed) = (ask.key, ask.closing, ask.input.clone());
        let naming = matches!(ask.kind, Kind::Name(_));
        if naming
            && choice == Choice::Save
            && let Err(e) = self.save_as(key, &typed)
        {
            if let Some(Popup::Ask(ask)) = self.popups.last_mut() {
                ask.error = language::error(&e);
            }
            return;
        }
        self.close_popup();
        match choice {
            Choice::Save if !naming => self.save_file(key, closing),
            Choice::Save if closing => self.close_file(key),
            Choice::Discard => self.close_file(key),
            Choice::Overwrite => self.save_over(key, closing, true),
            Choice::Reload => self.reload_file(key),
            Choice::Save | Choice::Cancel => {}
        }
    }
}
