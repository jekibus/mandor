//! The terminal that shows the screen now.

use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::thread::{self, JoinHandle, sleep};
use std::time::{Duration, Instant};

use super::{Frame, Result, Shared};
use crate::session::lock;

/// Parts of at most 8 KB that may wait for a slow connection.
const WAITING: usize = 16;

pub struct Viewer {
    pub id: u64,
    frames: SyncSender<Frame>,
    /// Something was left out because the connection is too slow.
    skipped: AtomicBool,
    stream: UnixStream,
    writer: JoinHandle<()>,
}

impl Viewer {
    pub fn new(id: u64, stream: &UnixStream, host: &Shared) -> Result<Self> {
        let (frames, waiting) = sync_channel(WAITING);
        let (out, host) = (stream.try_clone()?, host.clone());
        Ok(Self {
            id,
            frames,
            skipped: AtomicBool::new(false),
            stream: stream.try_clone()?,
            writer: thread::spawn(move || write(id, out, &waiting, &host)),
        })
    }

    /// Never waits: a lost connection must not hold up the sessions.
    pub fn show(&self, data: &[u8]) {
        let late = self.skipped.load(Ordering::Relaxed);
        if !late && !data.is_empty() && self.frames.try_send(Frame::Output(data.into())).is_err() {
            self.skipped.store(true, Ordering::Relaxed);
        }
    }

    pub fn goodbye(self, why: Frame) -> JoinHandle<()> {
        if self.frames.try_send(why).is_err() {
            let _ = self.stream.shutdown(Shutdown::Both);
        }
        self.writer
    }

    /// Give the last message a moment to arrive.
    pub fn finish(self, why: Frame) {
        let writer = self.goodbye(why);
        let deadline = Instant::now() + Duration::from_secs(1);
        while !writer.is_finished() && Instant::now() < deadline {
            sleep(Duration::from_millis(5));
        }
    }
}

fn write(id: u64, mut out: UnixStream, waiting: &Receiver<Frame>, host: &Shared) {
    loop {
        let next = waiting.try_recv().ok().or_else(|| {
            caught_up(id, host);
            waiting.recv().ok()
        });
        let Some(frame) = next else { break };
        if frame.write(&mut out).is_err() {
            break;
        }
    }
    let _ = out.shutdown(Shutdown::Both);
}

/// Everything is shown. If a part was left out, the screen is drawn again.
fn caught_up(id: u64, host: &Shared) {
    let host = lock(host);
    let viewer = host.viewer.as_ref().filter(|v| v.id == id);
    if viewer.is_some_and(|v| v.skipped.swap(false, Ordering::Relaxed)) {
        host.tell_screen();
    }
}
