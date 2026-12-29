//! Work in other threads, so that the screen does not freeze.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use anyhow::Result;

use super::App;
use crate::ipc::Reply;

type Then = Box<dyn FnOnce(&mut App) + Send>;

/// Work in other threads, so that the screen does not freeze. Results are handled when drawing.
pub struct Jobs {
    tx: Sender<Then>,
    rx: Receiver<Then>,
    /// So that the result is drawn right away instead of on the next turn.
    pub(super) wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Default for Jobs {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self { tx, rx, wake: None }
    }
}

pub fn respond(reply: &Sender<Reply>, result: Result<String>) {
    let (ok, text) = match result {
        Ok(text) => (true, text),
        Err(e) => (false, format!("{e:#}")),
    };
    let _ = reply.send(Reply { ok, text });
}

impl App {
    pub(super) fn work<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut App, T) + Send + 'static,
    ) {
        let (tx, wake) = (self.jobs.tx.clone(), self.jobs.wake.clone());
        thread::spawn(move || {
            let result = job();
            let _ = tx.send(Box::new(move |app: &mut App| then(app, result)));
            if let Some(wake) = wake {
                wake();
            }
        });
    }

    pub(super) fn finish_jobs(&mut self) {
        while let Ok(then) = self.jobs.rx.try_recv() {
            then(self);
        }
    }
}
