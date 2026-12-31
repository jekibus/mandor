//! The path of `mandor worker …` commands from the leader to the running Mandor.

#[cfg(target_os = "linux")]
pub mod mailbox;

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

/// Environment variable that is only given to leader sessions.
pub const SOCKET: &str = "MANDOR_SOCKET";
pub const LEADER: &str = "MANDOR_LEADER";

/// A question of Claude, and that its hook ended. The number of the connection comes last.
pub const ASK: &str = "ask";
pub const ASK_OVER: &str = "ask-over";

const TIMEOUT: Duration = Duration::from_secs(100);
const MAX: u64 = 1024 * 1024;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Request {
    pub leader: String,
    pub args: Vec<String>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    pub ok: bool,
    pub text: String,
}

/// A socket that is removed again when Mandor closes.
pub struct Server {
    pub path: PathBuf,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

/// `handle` receives a request and where to send the answer.
pub fn serve(
    base: &Path,
    handle: impl Fn(Request, Sender<Reply>) + Send + Clone + 'static,
) -> Result<Server> {
    let dir = base.join("run");
    fs::create_dir_all(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    let path = dir.join(format!("{}.sock", std::process::id()));
    // Left over from an old process that happened to have the same number.
    let _ = fs::remove_file(&path);
    let listener = UnixListener::bind(&path).context("cannot open the Mandor socket")?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let handle = handle.clone();
            thread::spawn(move || answer(&stream, handle));
        }
    });
    Ok(Server { path })
}

fn answer(
    mut stream: &UnixStream,
    handle: impl Fn(Request, Sender<Reply>) + Send + Clone + 'static,
) -> Option<()> {
    stream.set_read_timeout(Some(TIMEOUT)).ok()?;
    let mut line = String::new();
    BufReader::new(stream.take(MAX)).read_line(&mut line).ok()?;
    let mut request = serde_json::from_str::<Request>(&line);
    if let Ok(request) = &mut request
        && request.args.first().is_some_and(|a| a == ASK)
    {
        let id = uuid::Uuid::new_v4().simple().to_string();
        request.args.push(id.clone());
        watch(stream, &request.leader, id, handle.clone())?;
    }
    let bytes = serde_json::to_vec(&respond(request, handle)).ok()?;
    let sent = stream.write_all(&bytes);
    // `watch` still holds this connection, and the other side reads until it is closed.
    let _ = stream.shutdown(std::net::Shutdown::Both);
    sent.ok()
}

/// Tell when the other side is gone, because then its question has been answered.
fn watch(
    stream: &UnixStream,
    leader: &str,
    id: String,
    handle: impl Fn(Request, Sender<Reply>) + Send + 'static,
) -> Option<()> {
    stream.set_read_timeout(None).ok()?;
    let mut stream = stream.try_clone().ok()?;
    let leader = leader.to_string();
    thread::spawn(move || {
        while stream.read(&mut [0; 64]).is_ok_and(|n| n > 0) {}
        let args = vec![ASK_OVER.into(), id];
        handle(Request { leader, args }, channel().0);
    });
    Some(())
}

/// Let Mandor handle a request, and wait for its answer.
fn respond(request: serde_json::Result<Request>, handle: impl Fn(Request, Sender<Reply>)) -> Reply {
    match request {
        Ok(request) => {
            let waits = waits(&request);
            let (tx, rx) = channel();
            handle(request, tx);
            let answer = match waits {
                true => rx.recv().ok(),
                false => rx.recv_timeout(TIMEOUT).ok(),
            };
            answer.unwrap_or(Reply {
                ok: false,
                text: "Mandor did not answer, or a newer `worker wait` replaced this one".into(),
            })
        }
        Err(e) => Reply {
            ok: false,
            text: format!("cannot read the command: {e}"),
        },
    }
}

/// `worker wait` and questions may wait for as long as it takes.
fn waits(request: &Request) -> bool {
    let asks = request.args.first().is_some_and(|a| a == ASK);
    asks || request.args.last().is_some_and(|a| a == "wait")
}

/// Used by `mandor worker …`: send a request and wait for the answer.
pub fn ask(socket: &Path, request: &Request) -> Result<String> {
    let mut stream = UnixStream::connect(socket).context("Mandor is not running")?;
    if !waits(request) {
        stream.set_read_timeout(Some(TIMEOUT + Duration::from_secs(2)))?;
    }
    let mut line = serde_json::to_vec(request)?;
    line.push(b'\n');
    if line.len() as u64 > MAX {
        bail!("the task is too long");
    }
    stream.write_all(&line)?;
    let mut text = String::new();
    stream.read_to_string(&mut text)?;
    unpack(&text)
}

fn unpack(text: &str) -> Result<String> {
    let reply: Reply = serde_json::from_str(text).context("cannot read the answer from Mandor")?;
    if !reply.ok {
        bail!("{}", reply.text);
    }
    Ok(reply.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_and_answers() {
        // A socket path on macOS is at most 104 letters long.
        let base = PathBuf::from("/tmp").join(format!("mandor-{}", uuid::Uuid::new_v4().simple()));
        let server = serve(&base, |request, reply| {
            let ok = request.leader == "alfa";
            let text = request.args.join("+");
            reply.send(Reply { ok, text }).unwrap();
        });
        let server = server.unwrap();
        let request = |leader: &str| Request {
            leader: leader.into(),
            args: vec!["worker".into(), "text\nline two".into()],
        };
        let answer = ask(&server.path, &request("alfa")).unwrap();
        assert_eq!(answer, "worker+text\nline two");
        assert!(ask(&server.path, &request("other")).is_err());
        let path = server.path.clone();
        drop(server);
        assert!(!path.exists());
        fs::remove_dir(base.join("run")).unwrap();
        fs::remove_dir(&base).unwrap();
    }

    #[test]
    fn a_question_ends_with_its_answer_or_its_hook() {
        let base = PathBuf::from("/tmp").join(format!("mandor-{}", uuid::Uuid::new_v4().simple()));
        let (tx, rx) = channel();
        let server = serve(&base, move |request, reply| {
            tx.send((request.args, reply)).unwrap();
        });
        let path = server.as_ref().unwrap().path.clone();
        let request = || Request {
            leader: "alfa".into(),
            args: [ASK, "", "{}"].map(String::from).into(),
        };
        let socket = path.clone();
        let hook = thread::spawn(move || ask(&socket, &request()).unwrap());
        let (args, reply) = rx.recv().unwrap();
        let text = "answer".into();
        reply.send(Reply { ok: true, text }).unwrap();
        assert_eq!(hook.join().unwrap(), "answer");
        assert_eq!(rx.recv().unwrap().0, [ASK_OVER, &args[3]]);

        // Claude Code stops the hook once the user answered on the screen.
        let mut hook = UnixStream::connect(&path).unwrap();
        let line = serde_json::to_string(&request()).unwrap() + "\n";
        hook.write_all(line.as_bytes()).unwrap();
        let (args, _reply) = rx.recv().unwrap();
        drop(hook);
        assert_eq!(rx.recv().unwrap().0, [ASK_OVER, &args[3]]);
        drop(server);
        fs::remove_dir_all(&base).unwrap();
    }
}
