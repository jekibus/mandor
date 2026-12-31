//! The background process. It owns the PTY of the screen and shows it in one terminal at a time.

mod viewer;

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use portable_pty::{CommandBuilder, MasterPty, native_pty_system};
use signal_hook::consts::{SIGINT, SIGTERM, SIGUSR1};

use self::viewer::Viewer;
use super::wire::Frame;
use super::{INSIDE, SCREEN, signal, socket};
use crate::session::{Size, lock};

/// Written when the screen gives the terminal back. What follows are its last words.
const LEAVE: &[u8] = b"\x1b[?1049l";
/// How much of the last words is kept.
const LAST: usize = 4096;

struct Screen {
    pid: i32,
    pty: Box<dyn MasterPty + Send>,
    input: Sender<Vec<u8>>,
    /// It wrote something, so it is ready for our signals.
    ready: bool,
}

struct Host {
    base: PathBuf,
    args: Vec<String>,
    screen: Option<Screen>,
    viewer: Option<Viewer>,
    /// Number of the newest viewer.
    count: u64,
    last: Vec<u8>,
    left: bool,
    /// Gets the exit code of the screen.
    ended: Sender<u8>,
}

type Shared = Arc<Mutex<Host>>;

pub fn run(base: &Path, args: &[String]) -> Result<()> {
    let base = base.canonicalize()?;
    let file = File::create(base.join("run/host.lock"))?;
    // Two terminals opened Mandor at the same time: the other host serves both.
    if file.try_lock().is_err() {
        return Ok(());
    }
    let path = socket(&base);
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(&path).context("cannot open the screen socket")?;
    let (ended, end) = channel();
    let host = Arc::new(Mutex::new(Host {
        base,
        args: args.to_vec(),
        screen: None,
        viewer: None,
        count: 0,
        last: Vec::new(),
        left: false,
        ended,
    }));

    let mut signals = signal_hook::iterator::Signals::new([SIGUSR1, SIGINT, SIGTERM])?;
    let on_signal = host.clone();
    thread::spawn(move || {
        for sig in signals.forever() {
            let mut host = lock(&on_signal);
            match sig {
                SIGUSR1 => host.leave(None, &Frame::Detached),
                _ => host.stop(),
            }
        }
    });
    let accepting = host.clone();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let host = accepting.clone();
            thread::spawn(move || serve(&host, stream));
        }
    });

    let code = wait(&host, &end);
    let _ = fs::remove_file(&path);
    if let Some(code) = code {
        let mut host = lock(&host);
        let text = std::mem::take(&mut host.last);
        if let Some(viewer) = host.viewer.take() {
            drop(host);
            viewer.finish(Frame::Ended(code, text));
        }
    }
    crate::vault::close_later(false);
    Ok(())
}

/// The exit code of the screen, or `None` if no terminal ever came.
fn wait(host: &Shared, end: &Receiver<u8>) -> Option<u8> {
    match end.recv_timeout(Duration::from_secs(10)) {
        Err(RecvTimeoutError::Timeout) if lock(host).screen.is_some() => end.recv().ok(),
        code => code.ok(),
    }
}

/// One terminal, until it leaves or another one takes over.
fn serve(host: &Shared, mut stream: UnixStream) {
    let (cols, rows) = match Frame::read(&mut stream) {
        Ok(Frame::Size(cols, rows)) => (cols, rows),
        Ok(Frame::Stop) => return lock(host).stop(),
        _ => return,
    };
    let Ok(id) = enter(host, &stream, Size { cols, rows }) else {
        return;
    };
    while let Ok(frame) = Frame::read(&mut stream) {
        let host = lock(host);
        if host.viewer.as_ref().is_none_or(|v| v.id != id) {
            return;
        }
        match (frame, &host.screen) {
            (Frame::Input(data), Some(screen)) => drop(screen.input.send(data)),
            (Frame::Size(cols, rows), Some(screen)) => {
                let _ = screen.pty.resize(Size { cols, rows }.into());
            }
            _ => return,
        }
    }
    lock(host).leave(Some(id), &Frame::Detached);
}

fn enter(shared: &Shared, stream: &UnixStream, size: Size) -> Result<u64> {
    let mut host = lock(shared);
    if let Some(old) = host.viewer.take() {
        old.goodbye(Frame::Moved);
    }
    host.count += 1;
    let id = host.count;
    host.viewer = Some(Viewer::new(id, stream, shared)?);
    match &host.screen {
        Some(screen) => {
            let _ = screen.pty.resize(size.into());
            host.tell_screen();
        }
        None => match start(shared, &host, size) {
            Ok(screen) => host.screen = Some(screen),
            Err(e) => {
                host.last = format!("mandor: {e:#}\n").into_bytes();
                let _ = host.ended.send(1);
            }
        },
    }
    Ok(id)
}

fn start(shared: &Shared, host: &Host, size: Size) -> Result<Screen> {
    let pair = native_pty_system().openpty(size.into())?;
    let mut cmd = CommandBuilder::new(crate::process::program()?);
    cmd.arg(SCREEN);
    cmd.args(&host.args);
    cmd.cwd(std::env::current_dir()?);
    cmd.env(INSIDE, &host.base);
    let mut child = pair.slave.spawn_command(cmd)?;
    drop(pair.slave);
    let pid = child.process_id().map_or(0, |pid| pid as i32);

    // Written from its own thread: a busy screen must not hold up the rest.
    let mut writer = pair.master.take_writer()?;
    let (input, keys) = channel::<Vec<u8>>();
    thread::spawn(move || keys.iter().all(|data| writer.write_all(&data).is_ok()));

    let mut reader = pair.master.try_clone_reader()?;
    let (done, all_read) = channel::<()>();
    let shown = shared.clone();
    thread::spawn(move || {
        let _done = done;
        let mut buffer = [0; 8192];
        while let Ok(n @ 1..) = reader.read(&mut buffer) {
            lock(&shown).output(&buffer[..n]);
        }
    });
    let ended = host.ended.clone();
    thread::spawn(move || {
        let code = child.wait().map_or(1, |status| status.exit_code() as u8);
        // A leftover program can keep the PTY open, so this does not wait forever.
        let _ = all_read.recv_timeout(Duration::from_millis(500));
        let _ = ended.send(code);
    });
    Ok(Screen {
        pid,
        pty: pair.master,
        input,
        ready: false,
    })
}

impl Host {
    /// The host itself ends after the screen.
    fn stop(&self) {
        match &self.screen {
            Some(screen) => signal(screen.pid, SIGTERM),
            None => {
                let _ = self.ended.send(0);
            }
        }
    }

    /// Without `id`: whoever is watching.
    fn leave(&mut self, id: Option<u64>, why: &Frame) {
        if let Some(viewer) = self.viewer.take_if(|v| id.is_none_or(|id| v.id == id)) {
            viewer.goodbye(why.clone());
            self.tell_screen();
        }
    }

    /// The screen draws everything again for a new terminal, and notifies when there is none.
    fn tell_screen(&self) {
        if let Some(screen) = self.screen.as_ref().filter(|s| s.ready) {
            let watched = self.viewer.is_some();
            signal(screen.pid, if watched { SIGUSR1 } else { libc::SIGUSR2 });
        }
    }

    fn output(&mut self, data: &[u8]) {
        if let Some(screen) = self.screen.as_mut().filter(|s| !s.ready) {
            screen.ready = true;
            self.tell_screen();
        }
        let leave = data.windows(LEAVE.len()).position(|part| part == LEAVE);
        if let Some(at) = leave {
            self.last.clear();
            self.last.extend(&data[at + LEAVE.len()..]);
        } else {
            self.last.extend(data);
        }
        let extra = self.last.len().saturating_sub(LAST);
        self.last.drain(..extra);
        // The last words are shown by the client, after it restored the terminal.
        if !self.left
            && let Some(viewer) = &self.viewer
        {
            viewer.show(&data[..leave.unwrap_or(data.len())]);
        }
        self.left |= leave.is_some();
    }
}
