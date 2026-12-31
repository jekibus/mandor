//! Images and PDFs from Mandor on another computer open here, when the user clicks one there.
//! The click only sends the path. The file comes over a connection of its own, so that a large one
//! does not hold up copied text and notifications.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write, stdin, stdout};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::answer::Wait;
use super::news::{self, News};
use crate::files;

/// First argument of the program that sends one file. Not for users.
pub const PICTURE: &str = "--picture";
const LARGEST: u64 = 20 * 1024 * 1024;
/// Copies here are deleted after this time, because the other computer may keep them in a vault.
const KEEP: Duration = Duration::from_secs(24 * 60 * 60);
/// How long the other computer may need, plus the time for the file on a slow connection.
const ANSWER: Duration = Duration::from_secs(60);
/// Bytes per second.
const SLOWEST: u64 = 200 * 1024;
/// Text from shell settings may come before the file, but not without end.
const LINES: usize = 1000;

/// The line before the content.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Head {
    picture: String,
    size: u64,
}

fn check(name: &str, size: u64) -> Result<()> {
    if !files::opens_outside(name, false) {
        bail!("this is not an image or PDF");
    }
    if size > LARGEST {
        bail!("this file is too large to send: {} MB", size / 1024 / 1024);
    }
    Ok(())
}

/// In Mandor there: ask the computer that shows it to open this file, and wait until it is open.
pub fn offer(file: &Path) -> Result<()> {
    let path = file.to_str().context("this file name is not valid text")?;
    let size = fs::metadata(file)?.len();
    check(path, size)?;
    // Before asking, so that a quick answer is not missed.
    let wait = Wait::new(path);
    if !news::tell(&News::Open(path.into())) {
        bail!("images and PDFs open on a Mac that shows this Mandor with: mandor remote");
    }
    if !news::answers() {
        return Ok(());
    }
    wait.finish(ANSWER + Duration::from_secs(size / SLOWEST))
}

/// `mandor --picture` there: the path comes in as a line, because a shell would change it.
pub fn give() -> Result<()> {
    let mut path = String::new();
    stdin().lock().take(64 * 1024).read_line(&mut path)?;
    send(Path::new(path.trim_end_matches('\n')), &mut stdout().lock())
}

fn send(path: &Path, to: &mut impl Write) -> Result<()> {
    let path = path.canonicalize()?;
    let mut file = File::open(&path)?;
    let info = file.metadata()?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if !info.is_file() {
        bail!("this is not a regular file");
    }
    check(&name, info.len())?;
    let head = Head {
        picture: name.into(),
        size: info.len(),
    };
    writeln!(to, "{}", serde_json::to_string(&head)?)?;
    std::io::copy(&mut (&mut file).take(head.size), to)?;
    Ok(to.flush()?)
}

/// Here: get the file and open it. `ssh` runs `mandor --picture` there.
pub fn fetch(base: &Path, path: &str, mut ssh: Command) -> Result<()> {
    clean(base, KEEP);
    ssh.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = ssh
        .stderr(Stdio::null())
        .spawn()
        .context("cannot run ssh")?;
    let mut input = child.stdin.take().context("no input")?;
    let output = child.stdout.take().context("no output")?;
    let file = writeln!(input, "{path}")
        .map_err(Into::into)
        .and_then(|()| receive(base, output));
    // It may still be sending, if the file was refused here.
    let _ = child.kill();
    let _ = child.wait();
    files::open_here(&file?)
}

/// The other side is not trusted with where the file goes or what kind it is.
fn receive(base: &Path, from: impl Read) -> Result<PathBuf> {
    let mut from = BufReader::new(from);
    let mut found = None;
    for _ in 0..LINES {
        let mut line = Vec::new();
        if (&mut from).take(64 * 1024).read_until(b'\n', &mut line)? == 0 {
            break;
        }
        found = serde_json::from_slice::<Head>(&line).ok();
        if found.is_some() {
            break;
        }
    }
    let head = found.context("the file did not arrive")?;
    check(&head.picture, head.size)?;
    let name = Path::new(&head.picture).file_name();
    let name = name.context("the file has no name")?;
    let dir = folder(base).join(Uuid::new_v4().to_string());
    DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    let path = dir.join(name);
    let mut new = OpenOptions::new();
    let mut file = new.write(true).create_new(true).mode(0o600).open(&path)?;
    if std::io::copy(&mut from.take(head.size), &mut file)? < head.size {
        drop(file);
        let _ = fs::remove_dir_all(dir);
        bail!("the connection was lost before the whole file arrived");
    }
    Ok(path)
}

fn folder(base: &Path) -> PathBuf {
    base.join("run/pictures")
}

/// Delete copies older than this.
fn clean(base: &Path, keep: Duration) {
    for old in fs::read_dir(folder(base)).into_iter().flatten().flatten() {
        let time = old.metadata().and_then(|info| info.modified());
        let age = time.map(|t| SystemTime::now().duration_since(t).unwrap_or_default());
        if age.is_ok_and(|age| age >= keep) {
            let _ = fs::remove_dir_all(old.path());
        }
    }
}

/// Also while nothing new is opened, for as long as this program runs.
pub fn keep_clean(base: PathBuf) {
    std::thread::spawn(move || {
        loop {
            clean(&base, KEEP);
            std::thread::sleep(Duration::from_secs(60 * 60));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_arrives_whole_and_is_deleted_later() {
        let base = crate::tests::temp_dir();
        let body: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let source = base.join("two words é.png");
        fs::write(&source, &body).unwrap();
        let mut sent = b"Welcome!\n{\"other\":1}\n".to_vec();
        send(&source, &mut sent).unwrap();
        let got = receive(&base, &sent[..]).unwrap();
        assert_eq!(got.file_name(), source.file_name());
        assert_eq!(fs::read(&got).unwrap(), body);
        clean(&base, KEEP);
        assert!(got.exists());
        clean(&base, Duration::ZERO);
        assert!(!got.exists());

        // Cut off: nothing is left behind.
        assert!(receive(&base, &sent[..sent.len() - 1]).is_err());
        assert_eq!(fs::read_dir(folder(&base)).unwrap().count(), 0);
    }

    #[test]
    fn only_pictures_and_only_in_their_folder() {
        let base = crate::tests::temp_dir();
        let get = |name: &str, size: u64| {
            let head = Head {
                picture: name.into(),
                size,
            };
            let mut sent = serde_json::to_vec(&head).unwrap();
            sent.extend(b"\nabc");
            receive(&base, &sent[..])
        };
        assert!(get("run.command", 3).is_err());
        assert!(get("big.png", LARGEST + 1).is_err());
        let got = get("../../../out.png", 3).unwrap();
        assert!(got.starts_with(folder(&base)) && got.ends_with("out.png"));

        fs::write(base.join("secret.txt"), "x").unwrap();
        std::os::unix::fs::symlink(base.join("secret.txt"), base.join("a.png")).unwrap();
        assert!(send(&base.join("a.png"), &mut Vec::new()).is_err());
        assert!(receive(&base, &b"no such command\n"[..]).is_err());
    }
}
