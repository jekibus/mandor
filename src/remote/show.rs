//! Shows a Mandor from Windows on its own screen of this terminal.
//!
//! Windows draws its whole screen again when Mandor there starts and ends, with an empty line for
//! every row. On the normal screen those would push away what the user had, so Windows never gets to
//! see it: it is told nothing, and its wishes to switch screens are taken out.

use std::io::{Read, Write, stdout};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::Duration;

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::Processor;
use anyhow::{Context, Result};
use crossterm::execute;
use crossterm::terminal::{EnterAlternateScreen, size};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

use crate::session::Size;
use crate::terminal;

const ENTER: &[u8] = b"\x1b[?1049h";
const LEAVE: &[u8] = b"\x1b[?1049l";
/// What those do besides switching: keep the place of the cursor, and start empty.
const ENTERED: &[u8] = b"\x1b7\x1b[2J";
const LEFT: &[u8] = b"\x1b[2J\x1b8";
/// More than one screen of text.
const KEPT: usize = 256 * 1024;
/// A program that ssh left behind may keep its output open.
const PATIENCE: Duration = Duration::from_secs(1);

/// This terminal shows the other screen now.
static SHOWN: AtomicBool = AtomicBool::new(false);

/// Run it until it ends. Returns the exit code, and what was written outside Mandor, such as an
/// error or that Mandor keeps working.
pub fn run(mut ssh: Command, address: &str) -> Result<(Option<i32>, Vec<String>)> {
    SHOWN.store(true, Ordering::Release);
    execute!(stdout(), EnterAlternateScreen)?;
    let mut out = stdout();
    let _ = write!(out, "\x1b[2J\x1b[HConnecting to {address}...\r\n").and_then(|()| out.flush());
    // It reads the keys and the size from this terminal itself.
    ssh.stdout(Stdio::piped()).stderr(Stdio::piped());
    let ended = ssh.spawn().context("cannot run ssh").and_then(follow);
    // The other side cannot always clean up this terminal, for example when it was switched off.
    terminal::restore(true);
    SHOWN.store(false, Ordering::Release);
    ended
}

fn follow(mut ssh: Child) -> Result<(Option<i32>, Vec<String>)> {
    let output = ssh.stdout.take().context("no output")?;
    let errors = ssh.stderr.take().context("no errors")?;
    let output = reader(output, Filter::default(), |filter, data| {
        let mut screen = stdout().lock();
        let _ = screen
            .write_all(&filter.pass(data))
            .and_then(|()| screen.flush());
    });
    let errors = reader(errors, Vec::new(), |all, data| all.extend_from_slice(data));
    let code = ssh.wait()?.code();
    let filter = output.recv_timeout(PATIENCE).unwrap_or_default();
    let errors = errors.recv_timeout(PATIENCE).unwrap_or_default();
    // Some report 0 or 1 when they do not know.
    let size = size().ok().filter(|(cols, rows)| *cols > 9 && *rows > 4);
    let mut words = filter.words(size.unwrap_or((80, 24)));
    let errors = String::from_utf8_lossy(&errors).into_owned();
    words.extend(errors.lines().map(|l| l.trim_end().to_string()));
    words.retain(|line| !line.is_empty());
    Ok((code, words))
}

/// Read until the end in another thread, which then returns `state`.
fn reader<T: Send + 'static>(
    mut from: impl Read + Send + 'static,
    mut state: T,
    mut each: impl FnMut(&mut T, &[u8]) + Send + 'static,
) -> Receiver<T> {
    let (tx, rx) = channel();
    thread::spawn(move || {
        let mut buffer = [0; 16 * 1024];
        while let Ok(n @ 1..) = from.read(&mut buffer) {
            each(&mut state, &buffer[..n]);
        }
        let _ = tx.send(state);
    });
    rx
}

/// Ctrl+C before the connection is there must not leave the user on the other screen.
pub fn restore_when_stopped() -> Result<()> {
    let mut signals = signal_hook::iterator::Signals::new([SIGINT, SIGTERM, SIGHUP])?;
    thread::spawn(move || {
        if let Some(signal) = signals.forever().next() {
            if SHOWN.load(Ordering::Acquire) {
                terminal::restore(true);
            }
            std::process::exit(128 + signal);
        }
    });
    Ok(())
}

#[derive(Default)]
struct Filter {
    /// The start of a wish whose rest has not arrived.
    tail: Vec<u8>,
    /// Mandor is shown there.
    inside: bool,
    /// What was written outside Mandor since the last time.
    outside: Vec<u8>,
}

impl Filter {
    fn pass(&mut self, data: &[u8]) -> Vec<u8> {
        let mut data = [std::mem::take(&mut self.tail).as_slice(), data].concat();
        let cut = (1..ENTER.len())
            .rev()
            .find(|n| ENTER.starts_with(ending(&data, *n)) || LEAVE.starts_with(ending(&data, *n)));
        self.tail = data.split_off(data.len() - cut.unwrap_or(0));
        let mut out = Vec::with_capacity(data.len());
        let mut rest = data.as_slice();
        let next = |rest: &[u8]| {
            rest.windows(ENTER.len())
                .position(|w| w == ENTER || w == LEAVE)
        };
        while let Some(at) = next(rest) {
            self.keep(&rest[..at]);
            out.extend_from_slice(&rest[..at]);
            self.inside = rest[at..].starts_with(ENTER);
            self.outside.clear();
            out.extend_from_slice(if self.inside { ENTERED } else { LEFT });
            rest = &rest[at + ENTER.len()..];
        }
        self.keep(rest);
        out.extend_from_slice(rest);
        out
    }

    fn keep(&mut self, data: &[u8]) {
        if !self.inside {
            self.outside.extend_from_slice(data);
            let extra = self.outside.len().saturating_sub(KEPT);
            self.outside.drain(..extra);
        }
    }

    /// The lines that are visible at the end, as a terminal of this size shows them.
    fn words(&self, (cols, rows): (u16, u16)) -> Vec<String> {
        let size = Size { rows, cols };
        let mut term = Term::new(Config::default(), &size, VoidListener);
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, &self.outside);
        let mut lines = vec![String::new(); size.rows.into()];
        for cell in term.renderable_content().display_iter {
            if let Some(line) = lines.get_mut(cell.point.line.0.max(0) as usize) {
                line.push(cell.c);
            }
        }
        lines.iter().map(|l| l.trim_end().to_string()).collect()
    }
}

/// The last `n` bytes, or nothing that matches if there are fewer.
fn ending(data: &[u8], n: usize) -> &[u8] {
    data.len().checked_sub(n).map_or(b"none", |at| &data[at..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_never_reaches_the_normal_screen() {
        let empty = "\x1b[K\r\n".repeat(30);
        let all = format!(
            "\x1b[2J\x1b[HPassword:\r\n\x1b[?1049h\x1b[Hscreen\x1b[?1049l\x1b[H{empty}\x1b[2J\x1b[H\
Mandor keeps\x1b[1Cworking.\x1b[K{}\x1b[H",
            "\r\n\x1b[K".repeat(29)
        );
        // However it is cut into pieces.
        for size in [1, 3, 7, 5000] {
            let mut filter = Filter::default();
            let mut out = Vec::new();
            for part in all.as_bytes().chunks(size) {
                out.extend(filter.pass(part));
            }
            let out = String::from_utf8(out).unwrap();
            assert!(!out.contains("1049"), "{size}");
            assert!(out.contains("\x1b[Hscreen\x1b[2J\x1b8\x1b[H"), "{size}");
            let mut words = filter.words((60, 30));
            words.retain(|l| !l.is_empty());
            assert_eq!(words, ["Mandor keeps working."], "{size}");
        }
    }

    #[test]
    fn an_error_before_mandor_is_shown_is_kept() {
        let mut filter = Filter::default();
        filter.pass(b"\r\n\r\n\x1b[Hbash: mandor: command not found\r\n");
        assert_eq!(filter.words((60, 5))[0], "bash: mandor: command not found");
    }

    #[test]
    fn returns_the_code_and_both_kinds_of_errors() {
        let mut sh = Command::new("sh");
        sh.args(["-c", "echo one; echo two >&2; exit 3"]);
        sh.stdout(Stdio::piped()).stderr(Stdio::piped());
        let (code, words) = follow(sh.spawn().unwrap()).unwrap();
        assert_eq!(code, Some(3));
        assert_eq!(words, ["one", "two"]);
    }
}
