//! A file being edited: its content on screen, and its state on disk.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::sleep;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{Place, code, save};
use crate::editor::{Editor, Paint, Pos};

/// Colouring waits until the user has stopped typing for this long.
const PAUSE: Duration = Duration::from_millis(200);

#[derive(Default)]
pub struct Doc {
    pub editor: Editor,
    /// Has no file yet.
    pub untitled: bool,
    loaded: bool,
    /// Marker of the disk content this text is based on, and of the one last seen.
    base: Option<u64>,
    disk: Option<u64>,
    /// The editor state when it matches the disk.
    saved: Option<u64>,
    /// Newlines are written as `\r\n`.
    crlf: bool,
    jump: Option<usize>,
    /// The last version that was sent for colouring.
    asked: Option<u64>,
    latest: Arc<AtomicU64>,
}

/// Unsaved text, stored in `~/.mandor/drafts`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub place: Place,
    pub path: String,
    pub untitled: bool,
    text: String,
    base: Option<u64>,
    crlf: bool,
    cursor: Pos,
}

impl Doc {
    pub fn untitled() -> Self {
        Self {
            untitled: true,
            loaded: true,
            ..Self::default()
        }
    }

    pub fn restore(draft: &Draft) -> Self {
        let mut editor = Editor::new(&draft.text);
        editor.cursor = editor.text.clamp(draft.cursor);
        Self {
            editor,
            untitled: draft.untitled,
            loaded: true,
            base: draft.base,
            disk: draft.base,
            crlf: draft.crlf,
            ..Self::default()
        }
    }

    pub fn draft(&self, place: &Place, path: &str) -> Draft {
        Draft {
            place: place.clone(),
            path: path.into(),
            untitled: self.untitled,
            text: self.editor.text.whole(),
            base: self.base,
            crlf: self.crlf,
            cursor: self.editor.cursor,
        }
    }

    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// There is unsaved text. Undoing back to the original clears this.
    pub fn dirty(&self) -> bool {
        match self.untitled {
            true => !self.editor.text.is_empty(),
            false => self.loaded && self.saved != Some(self.editor.state()),
        }
    }

    /// The file was changed or deleted by someone else while there is unsaved text.
    pub fn conflict(&self) -> bool {
        !self.untitled && self.dirty() && self.disk != self.base
    }

    /// Marker of content that does not need to be loaded again.
    pub fn known(&self) -> Option<u64> {
        if self.dirty() { self.disk } else { self.base }
    }

    /// New content from disk. Unsaved text is never overwritten.
    pub fn read(&mut self, hash: u64, bytes: &[u8]) {
        self.disk = Some(hash);
        if !self.dirty() {
            self.load(hash, bytes);
        }
    }

    /// Use what is on disk, even if there is unsaved text.
    pub fn load(&mut self, hash: u64, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        let windows = text.matches("\r\n").count();
        self.crlf = windows > 0 && windows == text.matches('\n').count();
        match self.crlf {
            true => self.editor.reload(&text.replace("\r\n", "\n")),
            false => self.editor.reload(&text),
        }
        // Saving it would break the unknown characters.
        self.editor.locked = matches!(text, std::borrow::Cow::Owned(_));
        (self.base, self.disk) = (Some(hash), Some(hash));
        (self.loaded, self.saved) = (true, Some(self.editor.state()));
    }

    /// The file cannot be read, for example because it was deleted.
    pub fn missing(&mut self) {
        self.disk = None;
        if !self.dirty() {
            (self.loaded, self.base) = (false, None);
        }
    }

    pub fn text(&self) -> String {
        let text = self.editor.text.whole();
        if self.crlf {
            text.replace('\n', "\r\n")
        } else {
            text
        }
    }

    /// Marker of the disk content that may be overwritten.
    pub fn base(&self) -> Option<u64> {
        self.base
    }

    pub fn stored(&mut self, text: &str) {
        let hash = Some(save::hash(text.as_bytes()));
        if self.untitled {
            // Its name is only known now, so its colours are too.
            self.asked = None;
        }
        (self.base, self.disk, self.untitled) = (hash, hash, false);
        self.editor.seal();
        self.saved = Some(self.editor.state());
    }

    pub fn go_to(&mut self, line: usize) {
        self.jump = Some(line);
    }

    /// Jump to the requested line once the content is there.
    pub fn settle(&mut self) {
        if let Some(line) = self.jump.take_if(|_| self.loaded) {
            self.editor.show_line(line);
        }
    }

    /// Colouring work for another thread, if the content changed.
    pub fn painter(&mut self, path: &str) -> Option<impl FnOnce() -> Option<Painted> + use<>> {
        let version = self.editor.version;
        if !self.loaded || self.asked == Some(version) {
            return None;
        }
        let typing = self.asked.is_some() && self.dirty();
        self.asked = Some(version);
        self.latest.store(version, Ordering::Relaxed);
        let (latest, path) = (self.latest.clone(), path.to_string());
        let text = self.editor.text.whole();
        Some(move || {
            if typing {
                sleep(PAUSE);
            }
            let current = latest.load(Ordering::Relaxed) == version;
            current.then(|| (version, code::full(&path, &text)))
        })
    }
}

pub type Painted = (u64, Vec<Paint>);

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyModifiers};

    use super::*;

    fn loaded(bytes: &[u8]) -> Doc {
        let mut doc = Doc::default();
        doc.read(save::hash(bytes), bytes);
        doc
    }

    #[test]
    fn dirty_until_saved_or_undone() {
        let mut doc = loaded(b"a\r\nb\r\n");
        assert!(!doc.dirty());
        doc.editor.insert("x");
        assert!(doc.dirty() && !doc.conflict());
        assert_eq!(doc.text(), "xa\r\nb\r\n");
        let undo = crossterm::event::KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL);
        doc.editor.on_key(&undo);
        assert!(!doc.dirty());
        doc.editor.insert("y");
        doc.stored(&doc.text());
        assert!(!doc.dirty());
        // Typing after a save is not joined with what was already saved.
        doc.editor.insert("z");
        assert!(doc.dirty());
    }

    #[test]
    fn never_overwrites_unsaved_text() {
        let mut doc = loaded(b"a");
        doc.read(1, b"b");
        assert_eq!(doc.text(), "b");
        doc.editor.insert("x");
        doc.read(2, b"c");
        assert!(doc.conflict() && doc.text() == "xb");
        assert_eq!((doc.base(), doc.known()), (Some(1), Some(2)));
        let back = Doc::restore(&doc.draft(&Place::default(), "a"));
        assert!(back.dirty() && back.text() == "xb" && back.base() == Some(1));
        doc.missing();
        assert!(doc.conflict() && doc.loaded());
        assert!(loaded(b"\xff").editor.locked);
    }
}
