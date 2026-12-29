//! Undo and redo. Typing close together becomes one step.

use std::time::{Duration, Instant};

use super::text::{Pos, Text, after};

const GROUP: Duration = Duration::from_millis(300);
/// The oldest step is dropped after this many.
const STEPS: usize = 2000;

struct Edit {
    from: Pos,
    old: String,
    new: String,
}

struct Step {
    id: u64,
    edits: Vec<Edit>,
    /// Cursor position before this step.
    before: Pos,
}

#[derive(Default)]
pub struct Undo {
    done: Vec<Step>,
    undone: Vec<Step>,
    last_id: u64,
    /// The state before the oldest remembered step.
    floor: u64,
    typed: Option<Instant>,
}

impl Undo {
    /// Number of the current state. The same again after undoing back to that state.
    pub fn state(&self) -> u64 {
        self.done.last().map_or(self.floor, |s| s.id)
    }

    /// The next typing becomes a new step.
    pub fn seal(&mut self) {
        self.typed = None;
    }

    pub fn add(&mut self, from: Pos, old: String, new: String, before: Pos) {
        self.undone.clear();
        let edit = Edit { from, old, new };
        let near = self.typed.is_some_and(|t| t.elapsed() < GROUP);
        self.typed = Some(Instant::now());
        match self.done.last_mut().filter(|_| near) {
            Some(step) => step.edits.push(edit),
            None => {
                self.last_id += 1;
                self.done.push(Step {
                    id: self.last_id,
                    edits: vec![edit],
                    before,
                });
                if self.done.len() > STEPS {
                    self.floor = self.done.remove(0).id;
                }
            }
        }
    }

    /// Returns the new cursor position.
    pub fn undo(&mut self, text: &mut Text) -> Option<Pos> {
        self.seal();
        let step = self.done.pop()?;
        for e in step.edits.iter().rev() {
            text.replace(e.from, after(e.from, &e.new), &e.old);
        }
        let cursor = step.before;
        self.undone.push(step);
        Some(cursor)
    }

    pub fn redo(&mut self, text: &mut Text) -> Option<Pos> {
        self.seal();
        let step = self.undone.pop()?;
        let mut cursor = step.before;
        for e in &step.edits {
            text.replace(e.from, after(e.from, &e.old), &e.new);
            cursor = after(e.from, &e.new);
        }
        self.done.push(step);
        Some(cursor)
    }
}
