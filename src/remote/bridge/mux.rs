//! Many connections over one: every piece of data carries the number of its connection.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;

use anyhow::Result;

use crate::session::lock;

const OPEN: u8 = 0;
const DATA: u8 = 1;
/// This side sends nothing more.
const END: u8 = 2;
const BEAT: u8 = 3;
const PIECE: usize = 32 * 1024;
/// Pieces waiting for a slow program, 64 MB. More than that ends its connection, so that it cannot
/// hold up the others or fill the memory.
const WAITING: usize = 2048;

struct Line {
    to: SyncSender<Vec<u8>>,
    stream: Option<TcpStream>,
}

pub struct Mux {
    out: Mutex<Box<dyn Write + Send>>,
    lines: Mutex<HashMap<u32, Line>>,
}

impl Mux {
    pub fn new(out: impl Write + Send + 'static) -> Self {
        Self {
            out: Mutex::new(Box::new(out)),
            lines: Mutex::default(),
        }
    }

    fn send(&self, kind: u8, id: u32, data: &[u8]) -> std::io::Result<()> {
        let mut head = [0; 9];
        head[0] = kind;
        head[1..5].copy_from_slice(&id.to_be_bytes());
        head[5..].copy_from_slice(&(data.len() as u32).to_be_bytes());
        let mut out = lock(&self.out);
        out.write_all(&head)?;
        out.write_all(data)?;
        out.flush()
    }

    pub fn beat(&self) -> std::io::Result<()> {
        self.send(BEAT, 0, &[])
    }

    /// A new connection to `site`, until it ends.
    pub fn open(self: &Arc<Self>, id: u32, site: &str, stream: TcpStream) -> Result<()> {
        let waiting = self.expect(id);
        self.send(OPEN, id, site.as_bytes())?;
        self.join(id, stream, waiting);
        Ok(())
    }

    /// Data for this number can come from now on.
    pub fn expect(&self, id: u32) -> Receiver<Vec<u8>> {
        let (to, waiting) = sync_channel(WAITING);
        lock(&self.lines).insert(id, Line { to, stream: None });
        waiting
    }

    pub fn refuse(&self, id: u32) {
        lock(&self.lines).remove(&id);
        let _ = self.send(END, id, &[]);
    }

    /// Pass data on in both directions until both sides are done.
    pub fn join(self: &Arc<Self>, id: u32, stream: TcpStream, waiting: Receiver<Vec<u8>>) {
        let (Ok(mut write), Ok(spare)) = (stream.try_clone(), stream.try_clone()) else {
            return self.refuse(id);
        };
        if let Some(line) = lock(&self.lines).get_mut(&id) {
            line.stream = Some(spare);
        }
        let writer = thread::spawn(move || {
            for data in waiting {
                if write.write_all(&data).is_err() {
                    let _ = write.shutdown(Shutdown::Both);
                    return;
                }
            }
            let _ = write.shutdown(Shutdown::Write);
        });
        let mut read = stream;
        let mut buf = vec![0; PIECE];
        while let Ok(n @ 1..) = read.read(&mut buf) {
            if self.send(DATA, id, &buf[..n]).is_err() {
                break;
            }
        }
        let _ = self.send(END, id, &[]);
        let _ = writer.join();
    }

    /// Handle everything that comes in, until the end. `opened` gets the new connections.
    pub fn read(&self, mut from: impl Read, opened: impl Fn(u32, &str)) {
        let mut head = [0; 9];
        while from.read_exact(&mut head).is_ok() {
            let number = |at: usize| u32::from_be_bytes(head[at..at + 4].try_into().unwrap());
            let (id, size) = (number(1), number(5) as usize);
            let mut data = vec![0; size.min(PIECE)];
            if size > PIECE || from.read_exact(&mut data).is_err() {
                break;
            }
            match head[0] {
                OPEN => opened(id, &String::from_utf8_lossy(&data)),
                DATA => {
                    let mut lines = lock(&self.lines);
                    let full = lines.get(&id).is_some_and(|l| l.to.try_send(data).is_err());
                    if full && let Some(Line { stream, .. }) = lines.remove(&id) {
                        let _ = stream.map(|s| s.shutdown(Shutdown::Both));
                    }
                }
                END => drop(lock(&self.lines).remove(&id)),
                _ => {}
            }
        }
        self.end();
    }

    /// The other side is gone, and with it all connections.
    pub fn end(&self) {
        for (_, line) in lock(&self.lines).drain() {
            let _ = line.stream.map(|s| s.shutdown(Shutdown::Both));
        }
    }
}
