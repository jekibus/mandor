//! Copied text and notifications from Mandor on another computer. They come over a second
//! connection, because not every terminal app can take them from the first one.

use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write, stdin, stdout};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::{self, sleep};
use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::picture;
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

/// Everyone who shows this Mandor from another computer.
static VIEWERS: Mutex<Vec<UnixStream>> = Mutex::new(Vec::new());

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
            lock(&VIEWERS).push(viewer);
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
    viewers.retain_mut(|viewer| viewer.write_all(&line).is_ok());
    !viewers.is_empty()
}

/// `mandor --news` on the other computer: print the news until the connection ends. It waits
/// outside the vault, so it never keeps that open.
pub fn relay(base: &Path) -> Result<()> {
    thread::spawn(|| {
        let _ = std::io::copy(&mut stdin(), &mut std::io::sink());
        std::process::exit(0);
    });
    let print = |bytes: &[u8]| stdout().write_all(bytes).and_then(|()| stdout().flush());
    let mut buf = vec![0; 64 * 1024];
    loop {
        print(b"\n")?;
        if let Ok(mut mandor) = UnixStream::connect(socket(base)) {
            mandor.set_read_timeout(Some(BEAT))?;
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
/// this argument.
pub fn follow(base: PathBuf, ssh: impl Fn(&str) -> Command + Send + Sync + 'static) {
    let ssh = Arc::new(ssh);
    thread::spawn(move || {
        let mut left = ATTEMPTS;
        while left > 0 {
            left -= 1;
            let mut news = ssh(NEWS);
            // The other side stops when its input ends, so the pipe stays open until then.
            news.stdin(Stdio::piped()).stdout(Stdio::piped());
            if let Ok(mut child) = news.stderr(Stdio::null()).spawn() {
                let input = child.stdin.take();
                if let Some(output) = child.stdout.take() {
                    read(output, |news| {
                        left = usize::MAX;
                        match news {
                            // Copied text does not wait for it.
                            Some(News::Open(path)) => {
                                let (base, ssh) = (base.clone(), ssh.clone());
                                thread::spawn(move || {
                                    let ssh = ssh(picture::PICTURE);
                                    if let Err(e) = picture::fetch(&base, &path, ssh) {
                                        failed(&base, &path, &e);
                                    }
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
                drop(input);
                let _ = child.kill();
                let _ = child.wait();
            }
            sleep(RETRY);
        }
    });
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
        picture::offer(&image).unwrap();
        assert!(picture::offer(&base.join("run")).is_err());
        let mut line = String::new();
        viewer.read_line(&mut line).unwrap();
        let path = image.to_str().unwrap().to_string();
        read(line.as_bytes(), |n| {
            assert_eq!(n, Some(News::Open(path.clone())))
        });
    }
}
