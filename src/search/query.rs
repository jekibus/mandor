//! Search text that is only used after the user has stopped typing for a moment.

#[derive(Default)]
pub struct Query {
    text: String,
    /// Used for filtering, slightly behind what is being typed.
    applied: String,
    /// Increases with every keystroke.
    edits: u64,
    waiting: u64,
}

impl Query {
    /// What is being typed, for display.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn applied(&self) -> &str {
        &self.applied
    }

    pub fn paste(&mut self, text: &str) {
        self.text.extend(text.chars().filter(|c| !c.is_control()));
        self.edits += 1;
    }

    pub fn push(&mut self, c: char) {
        self.text.push(c);
        self.edits += 1;
    }

    pub fn pop(&mut self) {
        self.text.pop();
        self.edits += 1;
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.applied.clear();
        self.edits += 1;
    }

    /// New typing that is not scheduled for use yet.
    pub fn typed(&mut self) -> Option<u64> {
        let new = self.edits != self.waiting;
        self.waiting = self.edits;
        new.then_some(self.edits)
    }

    /// There is no newer typing than this.
    pub fn is_latest(&self, edit: u64) -> bool {
        edit == self.edits
    }

    /// Use what was typed. `true` if the list changed.
    pub fn apply(&mut self) -> bool {
        let changed = self.applied != self.text;
        self.applied.clone_from(&self.text);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_edit_counts() {
        let mut query = Query::default();
        assert_eq!(query.typed(), None);
        query.push('a');
        let first = query.typed().unwrap();
        assert_eq!(query.typed(), None);
        query.push('b');
        let second = query.typed().unwrap();
        assert!(!query.is_latest(first) && query.is_latest(second));
        assert_eq!((query.text(), query.applied()), ("ab", ""));
        assert!(query.apply() && !query.apply());
        assert_eq!(query.applied(), "ab");
    }
}
