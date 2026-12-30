//! Mandor keeps running while terminals come and go. Uses the real program.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// A terminal of 100 by 30, as in `src/background/wire.rs`.
fn connect(base: &Path) -> UnixStream {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(mut stream) = UnixStream::connect(base.join("run/screen.sock")) {
            let wait = Some(Duration::from_secs(20));
            stream.set_read_timeout(wait).unwrap();
            stream.write_all(b"S\0\0\0\x04\0\x64\0\x1e").unwrap();
            return stream;
        }
        assert!(Instant::now() < deadline, "the host did not start");
        sleep(Duration::from_millis(20));
    }
}

/// Read until a message of this kind that contains `text`.
fn wait_for(stream: &mut UnixStream, kind: u8, text: &str) {
    let mut seen = String::new();
    loop {
        let mut head = [0; 5];
        stream.read_exact(&mut head).expect("no more messages");
        let len = u32::from_be_bytes(head[1..].try_into().unwrap());
        let mut data = vec![0; len as usize];
        stream.read_exact(&mut data).unwrap();
        if head[0] == kind {
            seen += &String::from_utf8_lossy(&data);
            if seen.contains(text) {
                return;
            }
        }
    }
}

struct Host(Child);

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn keeps_running_while_terminals_come_and_go() {
    let base = std::env::temp_dir().join(format!("mandor-bg-{}", std::process::id()));
    std::fs::create_dir_all(base.join("run")).unwrap();
    let mut host = Command::new(env!("CARGO_BIN_EXE_mandor"));
    host.args(["--host", "sh:echo hello-screen; exec sleep 60"]);
    host.env("HOME", &base).env("MANDOR_HOME", &base);
    let host = host.stdin(Stdio::null()).spawn().unwrap();
    let mut host = Host(host);

    let mut first = connect(&base);
    wait_for(&mut first, b'O', "hello-screen");
    let mut second = connect(&base);
    wait_for(&mut first, b'M', "");
    wait_for(&mut second, b'O', "hello-screen");

    // Lost without a goodbye. The next terminal gets the whole screen again.
    drop(second);
    let mut third = connect(&base);
    wait_for(&mut third, b'O', "hello-screen");

    let pid = host.0.id().to_string();
    assert!(Command::new("kill").arg(&pid).status().unwrap().success());
    wait_for(&mut third, b'E', "");
    assert!(host.0.wait().unwrap().success());
    assert!(!base.join("run/screen.sock").exists());
    std::fs::remove_dir_all(&base).unwrap();
}
