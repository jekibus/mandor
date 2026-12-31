//! Sites that only this computer can reach, such as those behind its VPN, for Mandor on another
//! computer. That side listens on its own loopback address and accepts only programs of its vault.
//! This side connects only to the sites the user allowed. All connections share one SSH connection.

mod mux;
mod peer;

use std::io::{BufRead, BufReader, Read, Write, stdin, stdout};
use std::net::{Ipv4Addr, TcpListener, TcpStream, ToSocketAddrs};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::{self, sleep};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use self::mux::Mux;

/// First argument of the program that listens there. Not for users.
pub const BRIDGE: &str = "--bridge";
/// After text from shell settings, this line starts the connections.
const START: &str = "mandor-bridge 1";
const CONNECT: Duration = Duration::from_secs(10);
/// An old one can still be listening for a moment after a lost connection.
const LISTEN: Duration = Duration::from_secs(25);
const BEAT: Duration = Duration::from_secs(10);

/// `host:port` for each site. A pasted link is fine too.
pub fn parse(text: &str) -> Result<Vec<String>> {
    let mut sites = Vec::new();
    for word in text.split([' ', ',', '\n']).filter(|w| !w.is_empty()) {
        let (rest, port) = match word.split_once("://") {
            Some(("http", rest)) => (rest, Some("80")),
            Some(("https", rest)) => (rest, Some("443")),
            Some(_) => bail!("{word} is not a site"),
            None => (word, None),
        };
        let name = rest.split('/').next().unwrap_or_default();
        let (host, port) = match name.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (name, port),
        };
        let port = port.and_then(|p| p.parse::<u16>().ok()).filter(|p| *p > 0);
        let known = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-';
        let (Some(port), false, true) = (port, host.is_empty(), host.chars().all(known)) else {
            bail!("type a site with its port, for example 192.168.1.5:8000");
        };
        let site = format!("{}:{port}", host.to_lowercase());
        if !sites.contains(&site) {
            sites.push(site);
        }
    }
    Ok(sites)
}

/// Always the same for a site, so that browsers there can be set up once. Below the ports that
/// Linux gives to outgoing connections.
pub fn port(site: &str) -> u16 {
    let hash = site.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    20_000 + (hash % 10_000) as u16
}

/// `mandor --bridge` there: the sites come in as the first line.
pub fn listen() -> Result<()> {
    let mut input = BufReader::new(stdin());
    let mut line = String::new();
    (&mut input).take(64 * 1024).read_line(&mut line)?;
    let sites = parse(&line)?;
    let mut doors = Vec::new();
    for site in sites {
        doors.push((bind(&site)?, site));
    }
    println!("{START}");
    stdout().flush()?;
    serve(doors, input, stdout(), peer::allowed);
    // Threads may still wait for programs that are gone.
    std::process::exit(0);
}

fn bind(site: &str) -> Result<TcpListener> {
    let end = Instant::now() + LISTEN;
    loop {
        match TcpListener::bind((Ipv4Addr::LOCALHOST, port(site))) {
            Ok(listener) => return Ok(listener),
            Err(e) if Instant::now() > end => {
                return Err(e).with_context(|| format!("cannot listen for {site}"));
            }
            Err(_) => sleep(Duration::from_millis(500)),
        }
    }
}

/// Until the connection to the other side ends.
fn serve(
    doors: Vec<(TcpListener, String)>,
    input: impl Read,
    output: impl Write + Send + 'static,
    allowed: fn(&TcpStream) -> bool,
) {
    let mux = Arc::new(Mux::new(output));
    let next = Arc::new(AtomicU32::new(0));
    for (door, site) in doors {
        let (mux, next) = (mux.clone(), next.clone());
        thread::spawn(move || {
            for stream in door.incoming().flatten() {
                let (mux, next, site) = (mux.clone(), next.clone(), site.clone());
                thread::spawn(move || {
                    if allowed(&stream) {
                        let id = next.fetch_add(1, Ordering::Relaxed);
                        let _ = mux.open(id, &site, stream);
                    }
                });
            }
        });
    }
    let beat = mux.clone();
    thread::spawn(move || {
        // Fails when the other side is gone, even if nothing else tells.
        while beat.beat().is_ok() {
            sleep(BEAT);
        }
        beat.end();
    });
    mux.read(input, |_, _| {});
}

/// Here: connect for the other side, but only to these sites.
fn connect(sites: &[String], input: impl Read, output: impl Write + Send + 'static) {
    let mux = Arc::new(Mux::new(output));
    mux.read(input, |id, site| {
        let site = sites.iter().find(|s| **s == site).cloned();
        let waiting = mux.expect(id);
        let mux = mux.clone();
        // A site that does not answer must not hold up the others.
        thread::spawn(move || {
            let stream = site.and_then(|site| dial(&site).ok());
            match stream {
                Some(stream) => mux.join(id, stream, waiting),
                None => mux.refuse(id),
            }
        });
    });
}

fn dial(site: &str) -> Result<TcpStream> {
    let mut last = None;
    for address in site.to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, CONNECT) {
            Ok(stream) => return Ok(stream),
            Err(e) => last = Some(e),
        }
    }
    Err(last.map_or_else(|| anyhow::anyhow!("no address"), Into::into))
}

/// Here: keep it running for the sites that are shared now, and call `changed` with new ones. `ssh` runs Mandor there.
pub fn follow(
    shared: impl Fn() -> Vec<String> + Send + 'static,
    changed: impl Fn(&[String]) + Send + 'static,
    ssh: impl Fn(&str) -> Command + Send + 'static,
) {
    thread::spawn(move || {
        let mut now: Vec<String> = Vec::new();
        let mut child: Option<Child> = None;
        let mut again = Instant::now();
        loop {
            let ended = child
                .as_mut()
                .is_none_or(|c| !matches!(c.try_wait(), Ok(None)));
            let wanted = shared();
            if wanted != now || (ended && child.is_some()) {
                if let Some(mut old) = child.take() {
                    let _ = old.kill();
                    let _ = old.wait();
                }
                if wanted == now {
                    again = Instant::now() + Duration::from_secs(5);
                }
                if wanted != now {
                    changed(&wanted);
                }
                now = wanted;
            }
            if child.is_none() && !now.is_empty() && Instant::now() >= again {
                again = Instant::now() + Duration::from_secs(5);
                child = start(&now, ssh(BRIDGE)).ok();
            }
            sleep(Duration::from_secs(1));
        }
    });
}

fn start(sites: &[String], mut ssh: Command) -> Result<Child> {
    ssh.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = ssh.stderr(Stdio::null()).spawn()?;
    let mut to = child.stdin.take().context("no input")?;
    let from = child.stdout.take().context("no output")?;
    writeln!(to, "{}", sites.join(" "))?;
    let sites = sites.to_vec();
    thread::spawn(move || {
        let mut from = BufReader::new(from);
        let mut line = Vec::new();
        while (&mut from)
            .take(64 * 1024)
            .read_until(b'\n', &mut line)
            .is_ok_and(|n| n > 0)
        {
            if line.trim_ascii() == START.as_bytes() {
                return connect(&sites, from, to);
            }
            line.clear();
        }
    });
    Ok(child)
}

#[cfg(test)]
mod tests;
