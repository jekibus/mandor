//! Mandor: manages many Claude Code sessions from one screen.

mod app;
mod awake;
mod bar;
mod bases;
mod check;
mod claude;
mod cleanup;
mod columns;
mod command;
mod delivery;
#[cfg(test)]
mod delivery_tests;
mod desk;
mod details;
mod drafts;
mod editor;
mod files;
mod folder;
mod form;
mod forward;
mod github;
#[cfg(test)]
mod github_tests;
mod gitops;
mod inbox;
mod input;
mod ipc;
#[cfg(test)]
mod leader_tests;
mod limits;
mod manager;
mod notifier;
mod notify;
mod panel;
mod process;
mod search;
mod session;
mod single;
mod statusline;
mod store;
mod tabs;
mod terminal;
#[cfg(test)]
mod tests;
mod text;
mod trust;
#[cfg(test)]
mod ui_tests;
mod view;
mod worker;
#[cfg(test)]
mod worker_tests;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use crossterm::event::Event;
use crossterm::terminal::supports_keyboard_enhancement;
use ratatui::DefaultTerminal;
use ratatui::layout::Rect;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};

use crate::app::App;
use crate::process::{MARKER, Tracker, clean_old};
use crate::session::{Session, Size, Spec, lock};
use crate::store::Store;

const FRAME: Duration = Duration::from_millis(16);
const TICK: Duration = Duration::from_millis(500);
const USAGE: &str = "\
Usage: mandor [account | sh:command]...

  mandor             resume a past leader or create a new one
  mandor me work     open sessions for ~/.claude-me and ~/.claude-work
  mandor job sh:zsh  one Claude session and one shell";

enum Msg {
    Input(Event),
    Wake,
    Request(ipc::Request, Sender<ipc::Reply>),
    Quit,
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        // Old leaders keep using the guide from when their conversation was created.
        match std::env::var_os(ipc::LEADER) {
            Some(_) => println!("{}", command::latest_guide()?),
            None => println!("{USAGE}"),
        }
        return Ok(());
    }
    match args.first().map(String::as_str) {
        Some("worker" | "issue" | "pr" | "check" | "gh" | "fetch") => return command::worker(args),
        Some("statusline") => {
            statusline::run();
            return Ok(());
        }
        Some("hook") => {
            command::hook();
            return Ok(());
        }
        _ => {}
    }
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    let base = std::env::var_os("MANDOR_HOME").map_or(home.join(".mandor"), PathBuf::from);
    let _lock = match single::only(&base) {
        Ok(lock) => lock,
        Err(e) => {
            eprintln!("{e:#}");
            std::process::exit(1);
        }
    };
    let store = Store::load(&home, &base)?;
    let base = base.canonicalize().unwrap_or(base);
    let specs = specs(&store, &args)?;
    let tracker = Arc::new(Mutex::new(Tracker::new()));

    let mut term = ratatui::try_init().context("mandor must run in a terminal")?;
    let enhanced = supports_keyboard_enhancement().unwrap_or(false);
    let result = catch_unwind(AssertUnwindSafe(|| {
        run(&mut term, store, &base, &specs, &tracker, enhanced)
    }));
    terminal::restore(enhanced);

    let mut tracker = lock(&tracker);
    let left = tracker.shutdown();
    if left.is_empty() {
        tracker.forget(&base.join("run"));
    } else {
        eprintln!("mandor: these processes have not stopped: {left:?}");
    }
    result.unwrap_or_else(|_| bail!("mandor stopped because of an internal error"))
}

/// Sessions requested through arguments, without the popup.
fn specs(store: &Store, args: &[String]) -> Result<Vec<Spec>> {
    let spec = |arg: &String| match arg.strip_prefix("sh:") {
        None => claude::spec(store.home(), arg),
        Some(cmd) => Ok(Spec {
            name: cmd.split(' ').next().unwrap_or("sh").into(),
            program: "sh".into(),
            args: vec!["-c".into(), cmd.into()],
            env: Vec::new(),
            cwd: std::env::current_dir()?,
            leader: None,
            worker: None,
            tab_of: None,
        }),
    };
    args.iter().map(spec).collect()
}

fn run(
    term: &mut DefaultTerminal,
    mut store: Store,
    base: &Path,
    specs: &[Spec],
    tracker: &Arc<Mutex<Tracker>>,
    enhanced: bool,
) -> Result<()> {
    terminal::prepare(enhanced)?;
    let (tx, rx) = channel();
    let mut signals = signal_hook::iterator::Signals::new([SIGHUP, SIGINT, SIGTERM])?;
    let signal_tx = tx.clone();
    let signal_tracker = tracker.clone();
    thread::spawn(move || {
        if signals.forever().next().is_some() {
            let _ = signal_tx.send(Msg::Quit);
            // A safeguard if the display hangs: sessions are still stopped.
            thread::sleep(Duration::from_secs(3));
            lock(&signal_tracker).shutdown();
            std::process::exit(1);
        }
    });

    let full = Rect::from((Default::default(), term.size()?));
    // One signal for all sessions, so that heavy output does not flood the queue.
    let pending = Arc::new(AtomicBool::new(false));
    let (wake_tx, wake_pending) = (tx.clone(), pending.clone());
    let wake = move || {
        if !wake_pending.swap(true, Ordering::AcqRel) {
            let _ = wake_tx.send(Msg::Wake);
        }
    };
    let ready = wake.clone();
    let request_tx = tx.clone();
    let server = ipc::serve(base, move |request, reply| {
        let _ = request_tx.send(Msg::Request(request, reply));
    })?;
    store.link = Some(worker::Link::new(&server.path)?);
    let socket = server.path.to_string_lossy().to_string();
    let roots = tracker.clone();
    let spawner = move |spec: &Spec, size: Size| {
        // Locked while opening a session, so that a new one cannot slip through on exit.
        let mut tracker = lock(&roots);
        let mut spec = spec.clone();
        spec.env.push((MARKER.into(), tracker.marker().into()));
        let role = spec.leader.clone().map(|name| (ipc::LEADER, name));
        let role = role.or(spec.worker.clone().map(|id| (command::WORKER, id)));
        if let Some((name, value)) = role {
            spec.env.push((name.into(), value));
            spec.env.push((ipc::SOCKET.into(), socket.clone()));
        }
        let session = Session::spawn(&spec, size, wake.clone())?;
        if let Some(pid) = session.pid {
            let owner = spec.worker.as_ref().or(spec.tab_of.as_ref());
            tracker.add_root(pid, owner.map_or("", String::as_str));
        }
        Ok(session)
    };
    let mut app = App::new(store, Box::new(spawner), full);
    app.on_ready(ready);
    app.checks.tracker = Some(tracker.clone());
    app.awake.start = Some(awake::caffeinate);
    app.awake.battery = Some(awake::battery_low);
    app.outside = Some(files::open_outside);
    for spec in specs {
        app.open(spec)?;
    }
    if specs.is_empty() {
        app.close_popup();
    }

    let watch = tracker.clone();
    let run = base.join("run");
    thread::spawn(move || {
        clean_old(&run);
        loop {
            let mut tracker = lock(&watch);
            if tracker.refresh() {
                tracker.save(&run);
            }
            drop(tracker);
            thread::sleep(Duration::from_secs(1));
        }
    });
    thread::spawn(move || {
        while let Ok(event) = crossterm::event::read() {
            if tx.send(Msg::Input(event)).is_err() {
                return;
            }
        }
        // The terminal is gone.
        let _ = tx.send(Msg::Quit);
    });
    event_loop(term, app, &rx, &pending)
}

fn event_loop(
    term: &mut DefaultTerminal,
    mut app: App,
    rx: &Receiver<Msg>,
    pending: &AtomicBool,
) -> Result<()> {
    let mut dirty = true;
    let mut last = Instant::now() - TICK;
    while !app.quit {
        if (dirty && last.elapsed() >= FRAME) || last.elapsed() >= TICK {
            pending.store(false, Ordering::Release);
            term.draw(|f| app.draw(f))?;
            last = Instant::now();
            dirty = false;
        }
        let wait = if dirty { FRAME } else { TICK };
        match rx.recv_timeout(wait.saturating_sub(last.elapsed())) {
            Ok(Msg::Input(event)) => dirty |= app.handle(event),
            Ok(Msg::Wake) => dirty = true,
            Ok(Msg::Request(request, reply)) => {
                app.request(&request, reply);
                dirty = true;
            }
            Ok(Msg::Quit) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
    app.flush();
    Ok(())
}
