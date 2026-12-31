//! One session: a program in a PTY and the content of its screen.

mod outbox;
mod screen;

use std::io::{ErrorKind, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use alacritty_terminal::grid::Scroll;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::vte::ansi::Processor;
use anyhow::{Context, Result};
use portable_pty::{CommandBuilder, MasterPty, native_pty_system};

use self::outbox::Outbox;
use self::screen::{Info, Listener, Screen};
pub use self::screen::{Input, Size};
use crate::input;

/// History lines per session. Limited to save RAM.
const HISTORY: usize = 5000;
/// Belongs to the outer terminal, does not apply to the one Mandor creates.
const OUTER_TERMINAL: [&str; 3] = ["TERM_PROGRAM", "TERM_PROGRAM_VERSION", "TMUX"];

/// The program to run in a session.
#[derive(Clone)]
pub struct Spec {
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: PathBuf,
    /// Leader name, if this session belongs to a leader.
    pub leader: Option<String>,
    /// Worker ID, if this session belongs to a worker.
    pub worker: Option<String>,
    /// Worker ID, if this is a plain terminal in its folder.
    pub tab_of: Option<String>,
}

pub struct Session {
    pub name: String,
    pub cwd: PathBuf,
    pub leader: Option<String>,
    pub worker: Option<String>,
    /// The worker is waiting for the user's answer on its screen.
    pub attention: bool,
    /// Since when it has been waiting, in seconds since 1970.
    pub asked: Option<u64>,
    /// The last message from Claude Code, for example the cause of an error.
    pub message: String,
    /// Since when it has been working or waiting. Not known until it changes once.
    pub since: Option<u64>,
    /// What `working` was at the last draw.
    was: Option<bool>,
    /// The last answer.
    pub report: Option<String>,
    /// The last answer was looked up in the conversation.
    pub searched: bool,
    /// Mandor is checking the worker's result.
    pub checking: bool,
    outbox: Outbox,
    pub pid: Option<u32>,
    screen: Arc<Mutex<Screen>>,
    info: Arc<Mutex<Info>>,
    input: Sender<Vec<u8>>,
    master: Box<dyn MasterPty + Send>,
    size: Size,
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Session {
    /// `wake` is called from another thread whenever the screen or status changes.
    pub fn spawn(
        spec: &Spec,
        size: Size,
        wake: impl Fn() + Send + Clone + 'static,
    ) -> Result<Self> {
        let pair = native_pty_system().openpty(size.into())?;
        let mut cmd = CommandBuilder::new(&spec.program);
        cmd.args(&spec.args);
        cmd.cwd(&spec.cwd);
        for name in OUTER_TERMINAL {
            cmd.env_remove(name);
        }
        // Opened from inside Claude Code: do not pass on that session's identity and token.
        if std::env::var_os("CLAUDECODE").is_some() {
            for (name, _) in std::env::vars_os() {
                if name.to_string_lossy().starts_with("CLAUDE") {
                    cmd.env_remove(name);
                }
            }
        }
        cmd.env("TERM", "xterm-256color");
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }
        let mut child = pair
            .slave
            .spawn_command(cmd)
            .with_context(|| format!("cannot run {}", spec.program))?;
        drop(pair.slave);

        let (input, input_rx) = channel::<Vec<u8>>();
        let info = Arc::new(Mutex::new(Info {
            title: String::new(),
            last_output: Instant::now(),
            exit: None,
        }));
        let config = Config {
            scrolling_history: HISTORY,
            ..Config::default()
        };
        let listener = Listener {
            input: input.clone(),
            info: info.clone(),
        };
        let screen = Arc::new(Mutex::new(Screen {
            term: Term::new(config, &size, listener),
            parser: Processor::new(),
            anchor: None,
        }));

        // Written through its own thread: a busy program does not freeze the display.
        let mut writer = pair.master.take_writer()?;
        thread::spawn(move || {
            for bytes in input_rx {
                if writer
                    .write_all(&bytes)
                    .and_then(|()| writer.flush())
                    .is_err()
                {
                    break;
                }
            }
        });

        let mut reader = pair.master.try_clone_reader()?;
        let (out_screen, out_info, out_wake) = (screen.clone(), info.clone(), wake.clone());
        thread::spawn(move || {
            let mut buf = vec![0; 64 * 1024];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let mut guard = lock(&out_screen);
                        let Screen { term, parser, .. } = &mut *guard;
                        parser.advance(term, &buf[..n]);
                        drop(guard);
                        lock(&out_info).last_output = Instant::now();
                        out_wake();
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        });

        let pid = child.process_id();
        let exit_info = info.clone();
        thread::spawn(move || {
            let code = child.wait().map_or(1, |s| s.exit_code());
            lock(&exit_info).exit = Some(code);
            wake();
        });

        // A new worker: Claude may first ask whether this repo is trusted.
        let fresh = spec.worker.is_some() && !spec.args.iter().any(|a| a == "--resume");
        let mut session = Self {
            name: spec.name.clone(),
            cwd: spec.cwd.clone(),
            leader: spec.leader.clone(),
            worker: spec.worker.clone(),
            attention: false,
            asked: None,
            message: String::new(),
            since: None,
            was: None,
            report: None,
            searched: false,
            checking: false,
            outbox: Outbox::default(),
            pid,
            screen,
            info,
            input,
            master: pair.master,
            size,
        };
        if fresh {
            session.expect_question();
        }
        Ok(session)
    }

    pub fn screen(&self) -> MutexGuard<'_, Screen> {
        lock(&self.screen)
    }

    pub fn info(&self) -> MutexGuard<'_, Info> {
        lock(&self.info)
    }

    pub fn mode(&self) -> TermMode {
        *self.screen().term.mode()
    }

    pub fn alive(&self) -> bool {
        self.info().exit.is_none()
    }

    /// Claude Code puts a sign in front of its title: `✳` when it waits for a message, or a turning
    /// one while it works. `None` for other programs.
    pub fn working(&self) -> Option<bool> {
        let info = self.info();
        match info.title.chars().next()? {
            '✳' => Some(false),
            '◐'..='◓' | '\u{2801}'..='\u{28ff}' => Some(info.exit.is_none()),
            _ => None,
        }
    }

    /// Remember when it started or stopped working.
    fn track(&mut self) {
        let is = self.working();
        if is != self.was {
            // Already waiting when it was opened, so it is not known since when.
            let known = self.was.is_some() || is == Some(true);
            self.since = known.then(crate::text::now);
            self.was = is;
        }
    }

    pub fn busy(&self) -> bool {
        let info = self.info();
        info.exit.is_none() && info.last_output.elapsed() < Duration::from_millis(1500)
    }

    /// Nothing was printed for a moment.
    pub fn quiet(&self) -> bool {
        self.info().last_output.elapsed() > Duration::from_millis(200)
    }

    pub fn send(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.input.send(bytes);
        }
    }

    /// Paste text and then press Enter. With a pause, so that Enter is not taken as part of the text.
    fn submit(&self, text: &str) {
        let paste = input::paste(text, self.mode());
        let input = self.input.clone();
        thread::spawn(move || {
            let _ = input.send(paste);
            thread::sleep(Duration::from_millis(300));
            let _ = input.send(b"\r".to_vec());
        });
    }

    /// Stop the program and its children. `Tracker` cleans up the rest.
    pub fn stop(&self) {
        if let Some(pid) = self.pid.and_then(|p| i32::try_from(p).ok()) {
            // A program in a PTY always leads its own group.
            unsafe { libc::kill(-pid, libc::SIGTERM) };
        }
    }

    /// Like closing a terminal window. Interactive shells ignore SIGTERM.
    pub fn hang_up(&self) {
        if let Some(pid) = self.pid.and_then(|p| i32::try_from(p).ok())
            && self.alive()
        {
            unsafe { libc::kill(-pid, libc::SIGHUP) };
        }
    }

    /// The shell is running another program, not waiting for a command.
    pub fn running(&self) -> bool {
        let pid = self.pid.and_then(|p| i32::try_from(p).ok());
        let front = self.master.process_group_leader();
        self.alive() && front.is_some() && front != pid
    }

    pub fn scroll(&self, scroll: Scroll) {
        self.screen().term.scroll_display(scroll);
    }

    pub fn resize(&mut self, size: Size) {
        if size == self.size || size.rows == 0 || size.cols == 0 {
            return;
        }
        self.size = size;
        self.screen().term.resize(size);
        let _ = self.master.resize(size.into());
    }

    /// Show updates that are held back if the program does not end its synchronized update.
    pub fn flush_stale_sync(&self) {
        let mut guard = self.screen();
        let Screen { term, parser, .. } = &mut *guard;
        let deadline = parser.sync_timeout().sync_timeout();
        if deadline.is_some_and(|t| t <= Instant::now()) {
            parser.stop_sync(term);
        }
    }
}
