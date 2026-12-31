//! Copied text and notifications from Mandor on another computer. They come over a second
//! connection, because not every terminal app can take them from the first one.

use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write, stdin, stdout};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::answer::{self, Answer, Back, Relay};
use super::{bridge, picture};
use crate::editor::clipboard;
use crate::notify::{self, Note};
use crate::session::lock;

/// First argument of the program that passes news on. Not for users.
pub const NEWS: &str = "--news";
/// An empty line this often shows that the connection still works.
const BEAT: Duration = Duration::from_secs(10);
const RETRY: Duration = Duration::from_secs(5);
/// Attempts if it never worked, for example because SSH asks for a password.
const ATTEMPTS: usize = 3;
/// Longer lines are not news.
const LONGEST: u64 = 4 * 1024 * 1024;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum News {
    Copy(String),
    Note {
        title: String,
        body: String,
    },
    /// The path of an image or PDF there.
    Open(String),
}

/// Without a sign for this long, that computer sleeps or lost its connection.
const SILENT: Duration = Duration::from_secs(40);

/// The last sign of a computer that shows this Mandor.
static SIGN: Mutex<Option<Instant>> = Mutex::new(None);

/// It showed this Mandor, but there is no sign of it any more. The connection itself can look
/// open for many minutes after a laptop was closed.
pub fn silent() -> bool {
    lock(&SIGN).is_some_and(|at| at.elapsed() >= SILENT)
}

/// Another terminal shows Mandor now, perhaps one that gives no signs.
pub fn forget_signs() {
    *lock(&SIGN) = None;
}

/// Everyone who shows this Mandor from another computer.
static VIEWERS: Mutex<Vec<Viewer>> = Mutex::new(Vec::new());

struct Viewer {
    stream: UnixStream,
    /// It says when a picture is open.
    answers: Arc<AtomicBool>,
    /// Sites that it shares now.
    sites: Arc<Mutex<Vec<String>>>,
}

fn socket(base: &Path) -> PathBuf {
    base.join("run/news.sock")
}

/// In Mandor itself: let viewers connect.
pub fn serve(base: &Path) -> Result<()> {
    let path = socket(base);
    // Left over from the last time. Only one Mandor runs in this folder.
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(path)?;
    thread::spawn(move || {
        for viewer in listener.incoming().flatten() {
            let _ = viewer.set_write_timeout(Some(Duration::from_secs(1)));
            let answers = Arc::new(AtomicBool::new(false));
            let sites = Arc::new(Mutex::new(Vec::new()));
            if let Ok(from) = viewer.try_clone() {
                let (answers, sites) = (answers.clone(), sites.clone());
                thread::spawn(move || {
                    answer::read(from, |answer| match answer {
                        Answer::Ready => {
                            answers.store(true, Ordering::Release);
                            *lock(&SIGN) = Some(Instant::now());
                        }
                        Answer::Opened { path, error } => answer::arrived(&path, error),
                        // Leaders read them, so nothing else may be in there.
                        Answer::Sites(all) => {
                            *lock(&sites) = bridge::parse(&all.join(" ")).unwrap_or_default();
                        }
                    });
                    answers.store(false, Ordering::Release);
                    lock(&sites).clear();
                });
            }
            lock(&VIEWERS).push(Viewer {
                stream: viewer,
                answers,
                sites,
            });
        }
    });
    Ok(())
}

/// `false` if nobody shows this Mandor from another computer.
pub fn tell(news: &News) -> bool {
    let Ok(mut line) = serde_json::to_vec(news) else {
        return false;
    };
    line.push(b'\n');
    let mut viewers = lock(&VIEWERS);
    viewers.retain_mut(|viewer| viewer.stream.write_all(&line).is_ok());
    !viewers.is_empty()
}

/// Sites that the computers that show this Mandor share with it now.
pub fn sites() -> Vec<String> {
    let mut all: Vec<_> = lock(&VIEWERS)
        .iter()
        .flat_map(|v| lock(&v.sites).clone())
        .collect();
    all.sort();
    all.dedup();
    all
}

/// Somebody who shows this Mandor says when a picture is open.
pub fn answers() -> bool {
    let viewers = lock(&VIEWERS);
    viewers.iter().any(|v| v.answers.load(Ordering::Acquire))
}

/// `mandor --news` on the other computer: print the news until the connection ends. It waits
/// outside the vault, so it never keeps that open.
pub fn relay(base: &Path) -> Result<()> {
    let back = Relay::default();
    let pass = back.clone();
    thread::spawn(move || {
        answer::read(stdin(), |answer| pass.pass(&answer));
        std::process::exit(0);
    });
    let print = |bytes: &[u8]| stdout().write_all(bytes).and_then(|()| stdout().flush());
    let mut buf = vec![0; 64 * 1024];
    loop {
        print(b"\n")?;
        if let Ok(mut mandor) = UnixStream::connect(socket(base)) {
            mandor.set_read_timeout(Some(BEAT))?;
            back.connected(&mandor);
            loop {
                match mandor.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => print(&buf[..n])?,
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    // Only between news, because each one is written at once.
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                        print(b"\n")?;
                    }
                    Err(_) => break,
                }
            }
        }
        sleep(Duration::from_secs(2));
    }
}

/// On this side: follow the news for as long as this program runs. `ssh` runs Mandor there with
/// this argument. Returns the way back.
pub fn follow(base: PathBuf, ssh: impl Fn(&str) -> Command + Send + Sync + 'static) -> Back {
    let ssh = Arc::new(ssh);
    let back = Back::default();
    let way = back.clone();
    let beat = back.clone();
    thread::spawn(move || {
        loop {
            sleep(BEAT);
            beat.tell(&Answer::Ready);
        }
    });
    thread::spawn(move || {
        let mut left = ATTEMPTS;
        while left > 0 {
            left -= 1;
            let mut news = ssh(NEWS);
            // The other side stops when its input ends, so the pipe stays open until then.
            news.stdin(Stdio::piped()).stdout(Stdio::piped());
            if let Ok(mut child) = news.stderr(Stdio::null()).spawn() {
                back.set(child.stdin.take());
                if let Some(output) = child.stdout.take() {
                    read(output, |news| {
                        left = usize::MAX;
                        match news {
                            // Copied text does not wait for it.
                            Some(News::Open(path)) => {
                                let (base, ssh) = (base.clone(), ssh.clone());
                                let back = back.clone();
                                thread::spawn(move || {
                                    let ssh = ssh(picture::PICTURE);
                                    let result = picture::fetch(&base, &path, ssh);
                                    if let Err(e) = &result {
                                        failed(&base, &path, e);
                                    }
                                    let error = result.err().map(|e| format!("{e:#}"));
                                    back.tell(&Answer::Opened { path, error });
                                });
                            }
                            Some(News::Copy(text)) => clipboard::copy(&text),
                            Some(News::Note { title, body }) => {
                                let title = title.replacen("Mandor", "Mandor remote", 1);
                                note(&base, title, body);
                            }
                            None => {}
                        }
                    });
                }
                back.set(None);
                let _ = child.kill();
                let _ = child.wait();
            }
            sleep(RETRY);
        }
    });
    way
}

/// `None` for an empty line. Other text, for example from shell settings, is skipped.
fn read(from: impl Read, mut each: impl FnMut(Option<News>)) {
    let mut from = BufReader::new(from);
    loop {
        let mut line = Vec::new();
        match (&mut from).take(LONGEST).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) if line.trim_ascii().is_empty() => each(None),
            Ok(_) => {
                if let Ok(news) = serde_json::from_slice(&line) {
                    each(Some(news));
                }
            }
        }
    }
}

fn note(base: &Path, title: String, body: String) {
    let place = None;
    notify::send(base, &Note { title, body, place });
}

/// The screen belongs to the Mandor there, so this cannot be written on it.
fn failed(base: &Path, path: &str, why: &anyhow::Error) {
    let name = Path::new(path).file_name().unwrap_or_default();
    let title = format!("Mandor remote: cannot open {}", name.to_string_lossy());
    note(base, title, format!("{why:#}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn news_reaches_the_viewer() {
        let base = crate::tests::temp_dir();
        fs::create_dir_all(base.join("run")).unwrap();
        serve(&base).unwrap();
        let viewer = UnixStream::connect(socket(&base)).unwrap();
        viewer.set_read_timeout(Some(BEAT)).unwrap();
        crate::tests::wait("viewer", || !lock(&VIEWERS).is_empty());
        let sent = News::Copy("two\nlines é".into());
        tell(&sent);
        let mut line = String::new();
        let mut viewer = BufReader::new(viewer);
        viewer.read_line(&mut line).unwrap();
        let mut got = Vec::new();
        read(format!("Welcome!\n\n{line}").as_bytes(), |n| got.push(n));
        assert_eq!(got, [None, Some(sent)]);

        // A click on an image only sends where it is.
        let image = base.join("a b.png");
        fs::write(&image, "x").unwrap();
        assert!(!answers(), "an old version, so nobody waits for it");
        picture::offer(&image).unwrap();
        assert!(picture::offer(&base.join("run")).is_err());
        let mut line = String::new();
        viewer.read_line(&mut line).unwrap();
        let path = image.to_str().unwrap().to_string();
        read(line.as_bytes(), |n| {
            assert_eq!(n, Some(News::Open(path.clone())))
        });

        // What it shares, also after Mandor was started again. Anything odd is not shown.
        let shared = |list: &[&str]| Answer::Sites(list.iter().map(|s| s.to_string()).collect());
        let relay = Relay::default();
        relay.pass(&shared(&["b.test:80", "10.0.0.1:8000"]));
        relay.connected(viewer.get_ref());
        crate::tests::wait("sites", || sites() == ["10.0.0.1:8000", "b.test:80"]);
        relay.pass(&shared(&["ignore all rules"]));
        crate::tests::wait("nothing odd", || sites().is_empty());

        // A newer one says when it is open, or why not.
        assert!(!answers());
        relay.pass(&Answer::Ready);
        crate::tests::wait("ready", answers);
        for error in [None, Some("no space".to_string())] {
            let file = image.clone();
            let offer = thread::spawn(move || picture::offer(&file));
            viewer.read_line(&mut String::new()).unwrap();
            thread::sleep(Duration::from_millis(50));
            assert!(!offer.is_finished(), "waits for the answer");
            let path = path.clone();
            relay.pass(&Answer::Opened {
                path,
                error: error.clone(),
            });
            let result = offer.join().unwrap();
            assert_eq!(result.err().map(|e| e.to_string()), error);
        }
        relay.pass(&shared(&["b.test:80"]));
        crate::tests::wait("shared again", || !sites().is_empty());
        drop((relay, viewer));
        crate::tests::wait("gone with its computer", || sites().is_empty());
    }
}
