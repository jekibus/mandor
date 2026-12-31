//! Starts what the user sees, and handles its events.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use crossterm::event::Event;
use ratatui::DefaultTerminal;
use ratatui::layout::Rect;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM, SIGUSR1, SIGUSR2};
use signal_hook::iterator::Signals;

use crate::app::App;
use crate::process::{MARKER, Tracker, clean_old};
use crate::remote::news;
use crate::session::{Session, Size, Spec, lock};
use crate::store::Store;
use crate::{awake, background, claude, command, files, ipc, single, vault, worker};

const FRAME: Duration = Duration::from_millis(16);
const TICK: Duration = Duration::from_millis(500);

enum Msg {
    Input(Event),
    Wake,
    Request(ipc::Request, Sender<ipc::Reply>),
    /// A terminal shows Mandor now, or none does.
    Watched(bool),
    Quit,
}

/// Everything the user sees, with all sessions. Its terminal belongs to the background process.
pub fn run(home: &Path, base: &Path, args: &[String]) -> Result<()> {
    // Before anything is written: the background process may send signals from then on.
    let signals = Signals::new([SIGHUP, SIGINT, SIGTERM, SIGUSR1, SIGUSR2])?;
    let _lock = match single::only(base) {
        Ok(lock) => lock,
        Err(e) => {
            eprintln!("{e:#}");
            std::process::exit(1);
        }
    };
    let store = Store::load(home, base)?;
    let specs = specs(&store, args)?;
    let tracker = Arc::new(Mutex::new(Tracker::new()));

    let mut term = ratatui::try_init().context("mandor must run in a terminal")?;
    let result = catch_unwind(AssertUnwindSafe(|| {
        start(&mut term, store, base, &specs, &tracker, signals)
    }));
    ratatui::restore();

    let mut tracker = lock(&tracker);
    let left = tracker.shutdown();
    if left.is_empty() {
        tracker.forget(&base.join("run"));
    } else {
        eprintln!("mandor: these processes have not stopped: {left:?}");
    }
    let unused = result.unwrap_or_else(|_| bail!("mandor stopped because of an internal error"))?;
    if unused {
        eprintln!("Mandor stopped and locked the vault, because nobody used it for a while.");
    }
    Ok(())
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

fn start(
    term: &mut DefaultTerminal,
    mut store: Store,
    base: &Path,
    specs: &[Spec],
    tracker: &Arc<Mutex<Tracker>>,
    mut signals: Signals,
) -> Result<bool> {
    let (tx, rx) = channel();
    let signal_tx = tx.clone();
    let signal_tracker = tracker.clone();
    thread::spawn(move || {
        for signal in signals.forever() {
            if matches!(signal, SIGUSR1 | SIGUSR2) {
                let _ = signal_tx.send(Msg::Watched(signal == SIGUSR1));
                continue;
            }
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
    let handle = move |request, reply| {
        let _ = request_tx.send(Msg::Request(request, reply));
    };
    news::serve(base)?;
    let server = ipc::serve(base, handle.clone())?;
    store.link = Some(worker::Link::new(&server.path)?);
    let socket = server.path.to_string_lossy().to_string();
    let roots = tracker.clone();
    #[cfg(target_os = "linux")]
    let mut mailboxes = std::collections::HashMap::new();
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
        #[cfg(target_os = "linux")]
        if let Some(leader) = &spec.leader {
            let folder = ipc::mailbox::folder(&spec.cwd);
            // The old one is closed first, because it uses the same folder.
            mailboxes.remove(leader);
            let mailbox = ipc::mailbox::serve(leader, &folder, handle.clone())?;
            mailboxes.insert(leader.clone(), mailbox);
            let folder = folder.to_string_lossy().into();
            spec.env.push((ipc::mailbox::MAILBOX.into(), folder));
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
    if cfg!(target_os = "macos") {
        app.awake.start = Some(awake::caffeinate);
        app.awake.battery = Some(awake::battery_low);
    }
    app.outside = Some(files::open_outside);
    app.detach = Some(background::detach);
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

/// Keys, clicks, and pasted text. The mouse also reports when it only moves.
fn by_user(event: &Event) -> bool {
    use crossterm::event::MouseEventKind::Moved;
    match event {
        Event::Key(_) | Event::Paste(_) => true,
        Event::Mouse(m) => m.kind != Moved,
        _ => false,
    }
}

/// `true` if it ended because nobody used it.
fn event_loop(
    term: &mut DefaultTerminal,
    mut app: App,
    rx: &Receiver<Msg>,
    pending: &AtomicBool,
) -> Result<bool> {
    let mut dirty = true;
    let mut last = Instant::now() - TICK;
    let mut idle = vault::inside().then(vault::Idle::new);
    let mut touched = true;
    let mut unused = false;
    while !app.quit {
        if (dirty && last.elapsed() >= FRAME) || last.elapsed() >= TICK {
            pending.store(false, Ordering::Release);
            term.draw(|f| app.draw(f))?;
            last = Instant::now();
            dirty = false;
            touched |= std::mem::take(&mut app.phone.touched);
            let used = std::mem::take(&mut touched) || (idle.is_some() && app.in_use());
            if let Some(minutes) = idle.as_mut().and_then(|idle| idle.warn(used, last)) {
                app.locks_soon(minutes);
            }
            if idle.as_mut().is_some_and(|idle| idle.over(used, last)) {
                vault::close_later(true);
                unused = true;
            }
        }
        let wait = if dirty { FRAME } else { TICK };
        match rx.recv_timeout(wait.saturating_sub(last.elapsed())) {
            Ok(Msg::Input(event)) => {
                if by_user(&event) {
                    touched = true;
                    app.phone.used();
                }
                dirty |= app.handle(event);
            }
            Ok(Msg::Wake) => dirty = true,
            Ok(Msg::Watched(here)) => {
                app.watched(here);
                touched |= here;
                if here {
                    // `clear` would ask the terminal for its cursor and wait for the answer.
                    term.resize(Rect::from((Default::default(), term.size()?)))?;
                }
                dirty = true;
            }
            Ok(Msg::Request(request, reply)) => {
                app.request(&request, reply);
                dirty = true;
            }
            Ok(Msg::Quit) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
    app.flush();
    Ok(unused)
}
