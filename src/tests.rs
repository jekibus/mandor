//! Tests real sessions: actual programs in a PTY.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use alacritty_terminal::grid::Scroll;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::vte::ansi::{Color, NamedColor};

use crate::process::{MARKER, Tracker, clean_old, stop_all, stop_owner, tree};
use crate::session::{Session, Size, Spec};

static TEMP: AtomicUsize = AtomicUsize::new(0);

/// An empty folder for one test only.
pub fn temp_dir() -> PathBuf {
    let n = TEMP.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mandor-test-{:05}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn sh_spec(script: &str, env: Vec<(String, String)>) -> Spec {
    Spec {
        name: "test".into(),
        program: "sh".into(),
        args: vec!["-c".into(), script.into()],
        env,
        cwd: "/".into(),
        leader: None,
        worker: None,
        tab_of: None,
    }
}

fn sh(script: &str, env: Vec<(String, String)>) -> Session {
    let size = Size { rows: 10, cols: 40 };
    Session::spawn(&sh_spec(script, env), size, || {}).unwrap()
}

fn text(s: &Session) -> String {
    let screen = s.screen();
    let offset = screen.term.grid().display_offset() as i32;
    let end = Point::new(Line(9 - offset), Column(39));
    screen
        .term
        .bounds_to_string(Point::new(Line(-offset), Column(0)), end)
}

pub fn wait(what: &str, mut ok: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ok() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn shows_color_title_and_exit_code() {
    let s = sh(r"printf '\033]2;title\007\033[31mred'; exit 3", vec![]);
    wait("finished", || !s.alive() && text(&s).contains("red"));
    assert_eq!(s.info().exit, Some(3));
    assert_eq!(s.info().title, "title");
    let screen = s.screen();
    let cell = &screen.term.grid()[Line(0)][Column(0)];
    assert_eq!(cell.fg, Color::Named(NamedColor::Red));
}

#[test]
fn types_resizes_and_scrolls() {
    let mut s = sh("read x; echo got:$x; stty size; seq 1 50; cat", vec![]);
    s.resize(Size { rows: 10, cols: 33 });
    s.send(b"hello\r".to_vec());
    wait("last seq", || text(&s).contains("\n50"));
    s.scroll(Scroll::Top);
    let top = text(&s);
    assert!(top.contains("got:hello"), "{top}");
    assert!(top.contains("10 33"), "{top}");
}

fn alive(pid: i32) -> bool {
    unsafe { libc::kill(pid, 0) == 0 }
}

/// The PID a program printed in the form `pid=123;`.
fn pids(s: &Session) -> Vec<i32> {
    let out = text(s).replace('\n', "");
    let parts = out.split("pid=").skip(1);
    parts
        .filter_map(|p| p.split_once(';')?.0.parse().ok())
        .collect()
}

fn assert_shutdown(mut tracker: Tracker, s: &Session, pids: &[i32]) {
    assert!(pids.iter().all(|p| alive(*p)), "{pids:?}");
    assert_eq!(tracker.shutdown(), Vec::<i32>::new());
    wait("all stopped", || !pids.iter().any(|p| alive(*p)));
    wait("session stopped", || !s.alive());
}

/// A child that moves to its own session, becomes an orphan, and ignores signals
/// still stops, as long as the regular scan saw it.
#[test]
fn shutdown_stops_stubborn_orphans() {
    let mut tracker = Tracker::new();
    let script = "trap '' HUP TERM; \
        perl -MPOSIX -e 'if (fork) { sleep 1; exit } POSIX::setsid(); \
        $SIG{HUP}=$SIG{TERM}=\"IGNORE\"; $|=1; print \"pid=$$;\"; sleep 30'; \
        sleep 31 & echo \"pid=$!;\"; wait; sleep 32";
    let s = sh(script, vec![]);
    tracker.add_root(s.pid.unwrap(), "");
    wait("two pids", || {
        tracker.refresh();
        pids(&s).len() == 2
    });
    assert_shutdown(tracker, &s, &pids(&s));
}

/// A daemon that leaves before it could be scanned is recognised by its marker.
#[test]
fn shutdown_finds_instant_daemon() {
    let mut tracker = Tracker::new();
    let env = vec![
        (MARKER.to_string(), tracker.marker().to_string()),
        ("TEST_DAEMON".to_string(), "outside".to_string()),
    ];
    let exe = std::env::current_exe().unwrap();
    let script = format!(
        "'{}' --ignored --exact --nocapture tests::daemon_helper; sleep 33",
        exe.display()
    );
    let s = sh(&script, env);
    tracker.add_root(s.pid.unwrap(), "");
    wait("pid daemon", || pids(&s).len() == 1);
    assert_shutdown(tracker, &s, &pids(&s));
}

/// Not a test: run by `shutdown_finds_instant_daemon` as a separate process.
#[test]
#[ignore = "helper program"]
fn daemon_helper() {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    match std::env::var("TEST_DAEMON").as_deref() {
        Ok("outside") => {
            let mut cmd = Command::new(std::env::current_exe().unwrap());
            cmd.args(["--ignored", "--exact", "tests::daemon_helper"])
                .env("TEST_DAEMON", "inside")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            unsafe {
                cmd.pre_exec(|| {
                    libc::setsid();
                    Ok(())
                });
            }
            println!("pid={};", cmd.spawn().unwrap().id());
        }
        Ok("inside") => std::thread::sleep(Duration::from_secs(30)),
        _ => {}
    }
}

/// A background program whose parent finished before it could be scanned.
const BACKGROUND: &str = "sh -c 'nohup sleep 34 >/dev/null 2>&1 & echo \"pid=$!;\"'; cat";

#[test]
fn stops_one_worker_only() {
    let tracker = std::sync::Mutex::new(Tracker::new());
    let sessions = ["w1", "w2"].map(|owner| {
        let s = sh(BACKGROUND, vec![]);
        tracker.lock().unwrap().add_root(s.pid.unwrap(), owner);
        wait("pid", || pids(&s).len() == 1);
        s
    });
    let [one, two] = sessions.each_ref().map(|s| pids(s)[0]);
    assert_eq!(stop_owner(&tracker, "w1"), 0);
    wait("w1 stopped", || !alive(one) && !sessions[0].alive());
    assert!(alive(two) && sessions[1].alive());
    assert_shutdown(tracker.into_inner().unwrap(), &sessions[1], &[two]);
}

#[test]
fn stops_a_session_with_its_background_programs() {
    let [one, two] = [(); 2].map(|()| {
        let s = sh(BACKGROUND, vec![]);
        wait("pid", || pids(&s).len() == 1);
        s
    });
    let (mine, other) = (pids(&one)[0], pids(&two)[0]);
    let all = tree(one.pid.unwrap());
    assert_eq!(stop_all(&all), 0);
    wait("stopped", || !alive(mine) && !one.alive());
    assert!(alive(other) && two.alive());
    assert_eq!(stop_all(&tree(two.pid.unwrap())), 0);
}

#[test]
fn cleans_up_after_a_crash() {
    let run = temp_dir();
    let mut tracker = Tracker::new();
    let s = sh(BACKGROUND, vec![]);
    tracker.add_root(s.pid.unwrap(), "");
    wait("pid", || pids(&s).len() == 1);
    let pid = pids(&s)[0];
    assert!(tracker.refresh());
    tracker.save(&run);
    drop(tracker);

    // The Mandor that owns this record is still running.
    clean_old(&run);
    assert!(alive(pid));

    let file = run.join(format!("{}.json", std::process::id()));
    let mut saved: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    // Mandor's PID is now used by another program.
    saved["mandor"]["start"] = "formerly".into();
    std::fs::write(&file, saved.to_string()).unwrap();
    std::fs::write(file.with_extension("sock"), "").unwrap();
    clean_old(&run);
    wait("all stopped", || !alive(pid) && !s.alive());
    assert_eq!(std::fs::read_dir(&run).unwrap().count(), 0);
}

#[test]
fn selected_text_keeps_a_wrapped_line_whole() {
    let size = Size { rows: 5, cols: 10 };
    let script = "printf 'see https://a.example/login now\\r\\nnext'; sleep 5";
    let s = Session::spawn(&sh_spec(script, Vec::new()), size, || {}).unwrap();
    let area = ratatui::layout::Rect::new(3, 1, 10, 5);
    let mouse = |kind, column, row| {
        let modifiers = crossterm::event::KeyModifiers::NONE;
        let event = crossterm::event::MouseEvent {
            kind,
            column,
            row,
            modifiers,
        };
        crate::forward::mouse(&s, event, area)
    };
    wait("text", || {
        !s.screen().dialog().is_empty() && s.screen().dialog().len() == 5
    });
    let select = |from: (u16, u16), to: (u16, u16)| {
        s.screen().select_from(from.0, from.1);
        s.screen().select_to(to.0, to.1);
        s.screen().selected()
    };
    let url = Some("https://a.example/login".to_string());
    assert_eq!(select((0, 4), (2, 6)), url);
    // Backwards, and with the mouse.
    assert_eq!(select((2, 6), (0, 4)), url);
    use crossterm::event::{
        MouseButton::Left,
        MouseEventKind::{Down, Drag, Up},
    };
    assert!(mouse(Down(Left), 7, 1));
    assert!(s.screen().term.selection.is_none());
    assert!(mouse(Drag(Left), 9, 3));
    assert!(mouse(Up(Left), 9, 3));
    assert_eq!(s.screen().term.selection_to_string(), url);
    // A click alone copies nothing.
    mouse(Down(Left), 7, 1);
    assert_eq!(s.screen().selected(), None);
}
