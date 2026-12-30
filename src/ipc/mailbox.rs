//! The way from a leader to Mandor on Linux, through its own folder. The sandbox there can only
//! open all sockets or none, and all would include the one that presses keys in the Inbox.
//!
//! A command puts `<id>.ask` in the folder, writes the ID to the pipe `bell`, and reads the answer
//! from the pipe `<id>.reply`. Pipes wait by themselves, so nothing has to be checked regularly.

use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread;

use anyhow::{Context, Result, bail};

use super::{MAX, Reply, Request, TIMEOUT, respond, unpack, waits};

/// Environment variable with the folder, only given to leaders on Linux.
pub const MAILBOX: &str = "MANDOR_MAILBOX";
const BELL: &str = "bell";
const LONGEST: u64 = 64;

pub fn folder(leader: &Path) -> PathBuf {
    leader.join(".mandor")
}

/// Answers one leader until it is dropped.
pub struct Mailbox {
    bell: File,
    closed: Arc<AtomicBool>,
}

impl Drop for Mailbox {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        let _ = self.bell.write_all(b"\n");
    }
}

/// The folder belongs to `leader`, whatever name a request gives.
pub fn serve(
    leader: &str,
    folder: &Path,
    handle: impl Fn(Request, Sender<Reply>) + Send + Clone + 'static,
) -> Result<Mailbox> {
    // Left over from the last time.
    if fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) {
        fs::remove_dir_all(folder)?;
    }
    fs::DirBuilder::new().mode(0o700).create(folder)?;
    pipe(&folder.join(BELL))?;
    // The leader can change everything in its folder. Files are opened relative to this folder and
    // links are not followed, so that Mandor cannot be sent elsewhere.
    let flags = libc::O_DIRECTORY | libc::O_NOFOLLOW;
    let folder = OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(folder)?;
    // Also open for writing, so that reading goes on when a command closes it.
    let bell = open(&folder, BELL, libc::O_RDWR)?;
    let closed = Arc::new(AtomicBool::new(false));
    let (mut lines, stop) = (BufReader::new(bell.try_clone()?), closed.clone());
    let leader = leader.to_string();
    thread::spawn(move || {
        loop {
            let mut id = String::new();
            let read = lines.by_ref().take(LONGEST).read_line(&mut id);
            if stop.load(Ordering::Acquire) || read.is_ok_and(|n| n == 0) {
                return;
            }
            let id = id.trim();
            if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            let Ok(folder) = folder.try_clone() else {
                return;
            };
            let (id, leader, handle) = (id.to_string(), leader.clone(), handle.clone());
            thread::spawn(move || answer(&folder, &id, leader, handle));
        }
    });
    Ok(Mailbox { bell, closed })
}

fn answer(
    folder: &File,
    id: &str,
    leader: String,
    handle: impl Fn(Request, Sender<Reply>),
) -> Result<()> {
    let ask = open(folder, &format!("{id}.ask"), libc::O_RDONLY)?;
    if !ask.metadata()?.is_file() {
        bail!("not a file");
    }
    let mut text = String::new();
    ask.take(MAX).read_to_string(&mut text)?;
    let request = serde_json::from_str(&text).map(|r: Request| Request { leader, ..r });
    let reply = serde_json::to_vec(&respond(request, handle))?;
    let mut out = open(folder, &format!("{id}.reply"), libc::O_WRONLY)?;
    if !out.metadata()?.file_type().is_fifo() {
        bail!("not a pipe");
    }
    wait_when_full(&out);
    Ok(out.write_all(&reply)?)
}

/// Used by `mandor worker …` in a leader session.
pub fn ask(folder: &Path, request: &Request) -> Result<String> {
    let bell = OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(folder.join(BELL));
    let mut bell = bell.context("Mandor is not running")?;
    let text = serde_json::to_vec(request)?;
    if text.len() as u64 > MAX {
        bail!("the task is too long");
    }
    let id = uuid::Uuid::new_v4().simple().to_string();
    let _files = Files([
        folder.join(format!("{id}.ask")),
        folder.join(format!("{id}.reply")),
    ]);
    let [ask, reply] = &_files.0;
    fs::write(ask, text)?;
    pipe(reply)?;
    let mut reply = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(reply)?;
    bell.write_all(format!("{id}\n").as_bytes())?;
    let limit = match waits(request) {
        true => -1,
        false => TIMEOUT.as_millis() as i32 + 2000,
    };
    let mut poll = libc::pollfd {
        fd: reply.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    if unsafe { libc::poll(&mut poll, 1, limit) } < 1 {
        bail!("Mandor did not answer");
    }
    wait_when_full(&reply);
    let mut text = String::new();
    reply.read_to_string(&mut text)?;
    unpack(&text)
}

/// Removed when the command ends.
struct Files([PathBuf; 2]);

impl Drop for Files {
    fn drop(&mut self) {
        for file in &self.0 {
            let _ = fs::remove_file(file);
        }
    }
}

fn pipe(path: &Path) -> Result<()> {
    let name = CString::new(path.as_os_str().as_bytes())?;
    if unsafe { libc::mkfifo(name.as_ptr(), 0o600) } != 0 {
        return Err(std::io::Error::last_os_error()).context("cannot create a pipe");
    }
    Ok(())
}

/// Never waits for the other side, and never follows a link.
fn open(folder: &File, name: &str, mode: i32) -> Result<File> {
    let name = CString::new(name)?;
    let flags = mode | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC;
    let fd = unsafe { libc::openat(folder.as_raw_fd(), name.as_ptr(), flags) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let file = unsafe { File::from_raw_fd(fd) };
    if mode == libc::O_RDWR {
        wait_when_full(&file);
    }
    Ok(file)
}

/// From here on, reading and writing wait for the other side.
fn wait_when_full(file: &File) {
    unsafe {
        let flags = libc::fcntl(file.as_raw_fd(), libc::F_GETFL);
        libc::fcntl(file.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(text: &str) -> Request {
        Request {
            leader: "someone else".into(),
            args: vec!["worker".into(), text.into()],
        }
    }

    #[test]
    fn asks_and_answers_through_the_folder() {
        let folder = folder(&crate::tests::temp_dir());
        assert!(ask(&folder, &request("a")).is_err(), "nobody there");
        let serve = || {
            serve("alfa", &folder, |request, reply| {
                let ok = request.args[1] != "bad";
                let text = format!("{}+{}", request.leader, request.args[1]);
                reply.send(Reply { ok, text }).unwrap();
            })
        };
        let mailbox = serve().unwrap();
        // Larger than a pipe holds at once.
        let long = "x".repeat(300_000);
        assert_eq!(
            ask(&folder, &request(&long)).unwrap(),
            format!("alfa+{long}")
        );
        assert!(ask(&folder, &request("bad")).is_err());
        let asks: Vec<_> = (0..20)
            .map(|n| {
                let folder = folder.clone();
                thread::spawn(move || ask(&folder, &request(&n.to_string())).unwrap())
            })
            .collect();
        for (n, ask) in asks.into_iter().enumerate() {
            assert_eq!(ask.join().unwrap(), format!("alfa+{n}"));
        }
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "only the bell");
        drop(mailbox);
        // Opened again, with the old folder still there.
        let _mailbox = serve().unwrap();
        assert_eq!(ask(&folder, &request("b")).unwrap(), "alfa+b");
    }

    #[test]
    fn links_lead_nowhere() {
        let dir = crate::tests::temp_dir();
        let folder = folder(&dir);
        let (seen, requests) = std::sync::mpsc::channel();
        let _mailbox = serve("alfa", &folder, move |request, reply| {
            let _ = seen.send(request);
            let _ = reply.send(Reply {
                ok: true,
                text: "secret".into(),
            });
        });
        let mut bell = OpenOptions::new()
            .write(true)
            .open(folder.join(BELL))
            .unwrap();
        let target = dir.join("target");
        let text = serde_json::to_string(&request("a")).unwrap();
        fs::write(&target, &text).unwrap();
        let link = |id: &str, kind: &str| {
            std::os::unix::fs::symlink(&target, folder.join(format!("{id}.{kind}"))).unwrap();
        };
        let (first, second, third) = ("a".repeat(32), "b".repeat(32), "c".repeat(32));
        link(&first, "ask");
        fs::write(folder.join(format!("{second}.ask")), &text).unwrap();
        link(&second, "reply");
        fs::write(folder.join(format!("{third}.ask")), &text).unwrap();
        writeln!(bell, "../nonsense\n{first}\n{second}\n{third}").unwrap();
        for _ in 0..2 {
            requests.recv_timeout(TIMEOUT).unwrap();
        }
        thread::sleep(std::time::Duration::from_millis(100));
        assert!(
            requests.try_recv().is_err(),
            "a linked question is not read"
        );
        assert_eq!(
            fs::read_to_string(&target).unwrap(),
            text,
            "not overwritten"
        );
    }
}
