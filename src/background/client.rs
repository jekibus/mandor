//! The part in the user's terminal. It only passes on keys and what must be shown.

use std::fs::{self, File};
use std::io::{IsTerminal, Read, Write, stdin, stdout};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use crossterm::terminal::{
    EnterAlternateScreen, SetTitle, enable_raw_mode, size, supports_keyboard_enhancement,
};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM, SIGWINCH};

use super::wire::Frame;
use super::{HOST, INSIDE, is_inside, socket};
use crate::remote::REMOTE;
use crate::session::lock;
use crate::terminal;

/// Show the running Mandor in this terminal, or start one. Returns the exit code.
/// `guard` is let go once Mandor runs.
pub fn run(base: &Path, args: &[String], guard: Option<File>) -> Result<i32> {
    let dir = base.join("run");
    fs::create_dir_all(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    let base = base.canonicalize()?;
    if is_inside(std::env::var_os(INSIDE), &base) {
        bail!("this terminal is already inside Mandor");
    }
    if !stdin().is_terminal() || !stdout().is_terminal() {
        bail!("mandor must run in a terminal");
    }
    let stream = match UnixStream::connect(socket(&base)) {
        Ok(stream) => stream,
        Err(_) => start(&base, args)?,
    };

    drop(guard);

    enable_raw_mode()?;
    let enhanced = supports_keyboard_enhancement().unwrap_or(false);
    // On another computer, seen from there.
    let from_afar = std::env::var_os(REMOTE).is_some();
    let title = if from_afar { "MANDOR REMOTE" } else { "MANDOR" };
    let shown = crossterm::execute!(stdout(), EnterAlternateScreen, SetTitle(title))
        .and_then(|()| terminal::prepare(enhanced))
        .map_err(Into::into)
        .and_then(|()| show(stream));
    terminal::restore(enhanced);
    let _ = crossterm::execute!(stdout(), SetTitle(""));
    // Mouse moves that arrived meanwhile would otherwise be typed into the shell.
    unsafe { libc::tcflush(libc::STDIN_FILENO, libc::TCIFLUSH) };

    let (code, text) = match shown? {
        Some(Frame::Ended(code, text)) => (code, String::from_utf8_lossy(&text).into_owned()),
        Some(Frame::Moved) => (0, "Mandor was opened in another terminal.\n".into()),
        Some(_) => {
            let command = if from_afar { "mandor remote" } else { "mandor" };
            let text = "Mandor keeps working in the background. Type";
            (0, format!("{text} {command} to come back.\n"))
        }
        None => (
            1,
            "mandor: lost the connection to the background process\n".into(),
        ),
    };
    // Windows draws its whole screen again at the end, so only these words may be on it. The other
    // side then knows where they end.
    let text = match from_afar && std::env::var_os("WSL_DISTRO_NAME").is_some() {
        true => format!("\x1b[2J\x1b[H{text}"),
        false => text,
    };
    // The terminal may be gone, which is no reason to crash.
    let _ = stdout().write_all(text.as_bytes());
    Ok(code.into())
}

fn start(base: &Path, args: &[String]) -> Result<UnixStream> {
    let log = base.join("run/host.log");
    let file = File::create(&log)?;
    let mut host = Command::new(crate::process::program()?);
    host.arg(HOST).args(args).stdin(Stdio::null());
    host.stdout(file.try_clone()?).stderr(file);
    // Its own session, so that closing the terminal does not reach it.
    unsafe {
        host.pre_exec(|| match libc::setsid() {
            -1 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
    host.spawn()
        .context("cannot start the background process")?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Ok(stream) = UnixStream::connect(socket(base)) {
            return Ok(stream);
        }
        thread::sleep(Duration::from_millis(20));
    }
    let why = fs::read_to_string(log).unwrap_or_default();
    bail!("the background process did not start\n{}", why.trim())
}

/// Until the host says goodbye. `None` if the host is gone.
fn show(stream: UnixStream) -> Result<Option<Frame>> {
    let out = Arc::new(Mutex::new(stream.try_clone()?));
    let send = move |frame: Frame| frame.write(&mut *lock(&out)).is_ok();
    let (cols, rows) = size()?;
    send(Frame::Size(cols, rows));

    let left = Arc::new(AtomicBool::new(false));
    let leave = {
        let (left, stream) = (left.clone(), Arc::new(stream.try_clone()?));
        move || {
            left.store(true, Ordering::Release);
            let _ = stream.shutdown(Shutdown::Both);
        }
    };
    let mut signals = signal_hook::iterator::Signals::new([SIGWINCH, SIGHUP, SIGINT, SIGTERM])?;
    let (resized, stop) = (send.clone(), leave.clone());
    thread::spawn(move || {
        for signal in signals.forever() {
            if signal != SIGWINCH {
                return stop();
            }
            if let Ok((cols, rows)) = size() {
                resized(Frame::Size(cols, rows));
            }
        }
    });
    thread::spawn(move || {
        let mut buffer = [0; 8192];
        loop {
            match stdin().read(&mut buffer) {
                Ok(0) => return leave(),
                Ok(n) if !send(Frame::Input(buffer[..n].to_vec())) => return,
                Err(e) if e.kind() != std::io::ErrorKind::Interrupted => return leave(),
                _ => {}
            }
        }
    });

    let mut stream = stream;
    loop {
        match Frame::read(&mut stream) {
            Ok(Frame::Output(data)) => {
                let mut screen = stdout().lock();
                if screen
                    .write_all(&data)
                    .and_then(|()| screen.flush())
                    .is_err()
                {
                    return Ok(Some(Frame::Detached));
                }
            }
            Ok(frame) => return Ok(Some(frame)),
            Err(_) if left.load(Ordering::Acquire) => return Ok(Some(Frame::Detached)),
            Err(_) => return Ok(None),
        }
    }
}
