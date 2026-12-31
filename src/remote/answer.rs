//! What happened to a picture that was clicked in Mandor on another computer. The computer that
//! shows it tells this through the news connection, so that Mandor there can show it.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::process::ChildStdin;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};

use crate::session::lock;

/// Longer lines are not answers.
const LONGEST: u64 = 64 * 1024;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum Answer {
    /// This viewer answers. Older versions do not, so nobody must wait for them.
    Ready,
    /// All sites that Mandor may open through that computer now, as `host:port`.
    Sites(Vec<String>),
    /// The path as it was sent, and why it did not open.
    Opened { path: String, error: Option<String> },
}

impl Answer {
    fn line(&self) -> Vec<u8> {
        let mut line = serde_json::to_vec(self).unwrap_or_default();
        line.push(b'\n');
        line
    }
}

/// Calls `each` for every answer until the connection ends.
pub fn read(from: impl Read, mut each: impl FnMut(Answer)) {
    let mut from = BufReader::new(from);
    loop {
        let mut line = Vec::new();
        match (&mut from).take(LONGEST).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                if let Ok(answer) = serde_json::from_slice(&line) {
                    each(answer);
                }
            }
        }
    }
}

type Waiting = (String, Sender<Option<String>>);
static WAITING: Mutex<Vec<Waiting>> = Mutex::new(Vec::new());

/// In Mandor: waits until this picture is open there.
pub struct Wait {
    path: String,
    answer: Receiver<Option<String>>,
}

impl Wait {
    pub fn new(path: &str) -> Self {
        let (tx, answer) = channel();
        lock(&WAITING).push((path.into(), tx));
        let path = path.into();
        Self { path, answer }
    }

    pub fn finish(self, limit: Duration) -> Result<()> {
        match self.answer.recv_timeout(limit) {
            Ok(None) => Ok(()),
            Ok(Some(error)) => Err(anyhow!("{error}")),
            Err(_) => Err(anyhow!(
                "the other computer did not say that it opened this file, try again"
            )),
        }
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        lock(&WAITING).retain(|(path, _)| *path != self.path);
    }
}

/// The first answer counts, if several computers show this Mandor.
pub fn arrived(path: &str, error: Option<String>) {
    for (_, tx) in lock(&WAITING).extract_if(.., |w| w.0 == path) {
        let _ = tx.send(error.clone());
    }
}

/// In `mandor --news`: passes answers on to Mandor, also after it was started again.
#[derive(Clone, Default)]
pub struct Relay(Arc<Mutex<Passed>>);

#[derive(Default)]
struct Passed {
    ready: bool,
    sites: Vec<String>,
    mandor: Option<UnixStream>,
}

impl Relay {
    pub fn pass(&self, answer: &Answer) {
        let mut state = lock(&self.0);
        match answer {
            Answer::Ready => state.ready = true,
            Answer::Sites(sites) => state.sites = sites.clone(),
            Answer::Opened { .. } => {}
        }
        if let Some(mandor) = &mut state.mandor {
            let _ = mandor.write_all(&answer.line());
        }
    }

    pub fn connected(&self, mandor: &UnixStream) {
        let mut state = lock(&self.0);
        let mut lines = Vec::new();
        if state.ready {
            lines.extend(Answer::Ready.line());
        }
        if !state.sites.is_empty() {
            lines.extend(Answer::Sites(state.sites.clone()).line());
        }
        state.mandor = mandor.try_clone().ok();
        if let Some(mandor) = &mut state.mandor {
            let _ = mandor.write_all(&lines);
        }
    }
}

/// On the computer that shows it: the way back. It changes when the connection is made again.
#[derive(Clone, Default)]
pub struct Back(Arc<Mutex<(Option<ChildStdin>, Vec<String>)>>);

impl Back {
    pub fn set(&self, input: Option<ChildStdin>) {
        let sites = {
            let mut state = lock(&self.0);
            state.0 = input;
            state.1.clone()
        };
        self.tell(&Answer::Ready);
        self.tell(&Answer::Sites(sites));
    }

    /// The sites that are shared from now on.
    pub fn share(&self, sites: &[String]) {
        lock(&self.0).1 = sites.to_vec();
        self.tell(&Answer::Sites(sites.to_vec()));
    }

    pub fn tell(&self, answer: &Answer) {
        if let Some(input) = &mut lock(&self.0).0 {
            let _ = input.write_all(&answer.line()).and_then(|()| input.flush());
        }
    }
}
