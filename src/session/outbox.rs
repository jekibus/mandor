//! Messages for Claude, held until its input box is ready.
//!
//! An Enter that comes too early is lost while Claude is starting, and an Enter during a
//! dialog can approve a permission the user has not read.

use std::time::{Duration, Instant};

use super::{Input, Session};
use crate::language::en;

/// How long to wait before making sure a message was sent.
const CONFIRM: Duration = Duration::from_secs(2);

#[derive(Default)]
pub struct Outbox {
    waiting: Vec<String>,
    /// Claude has finished starting.
    ready: bool,
    /// The message is typed, but Claude has not reported receiving it.
    typed: Option<Instant>,
    /// Just opened: Claude may ask something first, for example whether the folder is trusted.
    asking: bool,
    /// The user has touched this session since Claude asked.
    touched: bool,
}

impl Session {
    /// Leave a message. `false` if it cannot be sent right away.
    pub fn queue(&mut self, text: &str) -> bool {
        self.outbox.waiting.push(text.into());
        self.deliver();
        self.outbox.waiting.is_empty()
    }

    /// Mark as needing an answer until the input box appears.
    pub fn expect_question(&mut self) {
        self.attention = true;
        self.outbox.asking = true;
    }

    /// The user typed or clicked. The mark only goes away once the dialog is closed.
    pub fn touch(&mut self) {
        self.outbox.touched = true;
    }

    /// What the user is being asked, for the Inbox.
    pub fn waiting(&self) -> Option<&'static str> {
        if !self.attention || !self.alive() {
            return None;
        }
        // While the screen is still being drawn, there may not be a question.
        if self.outbox.asking && (self.busy() || self.screen().blank()) {
            return None;
        }
        Some(match self.screen().input() {
            Input::Hidden => en("question"),
            _ => en("notice"),
        })
    }

    /// The question on one line without its answer choices, or the error message.
    pub fn asks(&self) -> String {
        let screen = self.screen();
        let lines = match screen.input() {
            Input::Hidden => screen.dialog(),
            _ => Vec::new(),
        };
        let lines = lines.iter().map(|l| l.trim());
        let text = lines.take_while(|l| !l.starts_with('❯'));
        // "Ask · Colour" is only the title of the dialog.
        let text: Vec<_> = text.filter(|l| !l.starts_with("Ask ·")).collect();
        match text.is_empty() {
            true => self.message.lines().next().unwrap_or_default().into(),
            false => text.join(" · "),
        }
    }

    /// Claude reports through a hook, so it must have started.
    pub fn heard(&mut self, event: &str) {
        self.outbox.ready = true;
        self.outbox.touched = false;
        // Already working, so its first question has been answered.
        self.outbox.asking &= event == "Notification";
        if event == "UserPromptSubmit" {
            self.outbox.typed = None;
        }
        if event == "Stop" && !self.message.trim().is_empty() {
            self.report = Some(self.message.clone());
        }
    }

    /// Called on every draw.
    pub fn deliver(&mut self) {
        self.track();
        if self.outbox.asking {
            // Claude asks more than once, so it stays marked after one answer.
            let done = self.screen().input() == Input::Empty;
            self.outbox.asking = !done;
            self.attention = !done;
        }
        if self.outbox.touched && self.screen().input() != Input::Hidden {
            self.outbox.touched = false;
            self.attention = false;
        }
        self.asked = match self.attention {
            true => self.asked.or(Some(crate::text::now())),
            false => None,
        };
        if let Some(at) = self.outbox.typed {
            if at.elapsed() < CONFIRM {
                return;
            }
            // Only once, so that text the user writes afterwards is not sent along.
            self.outbox.typed = None;
            if self.screen().input() == Input::Draft {
                self.send(b"\r".to_vec());
            }
            return;
        }
        if self.outbox.waiting.is_empty() || self.screen().input() != Input::Empty {
            return;
        }
        if !self.outbox.ready && self.busy() {
            return;
        }
        self.outbox.ready = true;
        let text = std::mem::take(&mut self.outbox.waiting).join("\n\n");
        self.submit(&text);
        self.outbox.typed = Some(Instant::now());
    }
}
