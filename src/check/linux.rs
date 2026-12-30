//! The sandbox of Linux, with `bwrap`. As strict as `mac.sb`: only write in the worktree, no
//! outgoing network, no sockets of other programs.

use std::fs;
use std::io::{PipeReader, Write, pipe};
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Result, bail};

pub const NEEDS: &str = "cannot run the check (it needs bwrap: sudo apt install bubblewrap)";

pub struct Cage {
    /// Empty folders in place of what a check may not create. Git does not see empty folders.
    made: Vec<PathBuf>,
    _rules: PipeReader,
}

impl Drop for Cage {
    fn drop(&mut self) {
        for path in &self.made {
            // Only works while it is empty.
            let _ = fs::remove_dir(path);
        }
    }
}

pub fn command(
    worktree: &Path,
    temp: &Path,
    command: &str,
    hidden: &[PathBuf],
) -> Result<(Command, Cage)> {
    let (rules, mut input) = pipe()?;
    input.write_all(&filter())?;
    drop(input);
    let mut cage = Cage {
        made: Vec::new(),
        _rules: rules,
    };
    let mut cmd = Command::new("bwrap");
    cmd.args(["--unshare-net", "--unshare-pid", "--unshare-ipc"]);
    cmd.args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"]);
    for path in hidden.iter().filter_map(|p| p.canonicalize().ok()) {
        match path.is_dir() {
            true => cmd.arg("--tmpfs").arg(path),
            false => cmd.args(["--ro-bind", "/dev/null"]).arg(path),
        };
    }
    for path in [worktree, temp] {
        cmd.arg("--bind").args([path, path]);
    }
    for name in [".git", ".mcp.json", ".claude"] {
        let path = worktree.join(name);
        match fs::symlink_metadata(&path) {
            // Only what the link points to would be protected, not the link.
            Ok(m) if m.is_symlink() => bail!("{name} is a link, so the check cannot protect it"),
            Ok(_) => {}
            Err(_) if name == ".git" => continue,
            Err(_) => {
                fs::create_dir(&path)?;
                cage.made.push(path.clone());
            }
        }
        cmd.arg("--ro-bind").args([&path, &path]);
    }
    let fd = cage._rules.as_raw_fd();
    cmd.args(["--seccomp", &fd.to_string()]);
    unsafe {
        // Rust closes it for the new program otherwise.
        cmd.pre_exec(move || match libc::fcntl(fd, libc::F_SETFD, 0) {
            -1 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
    cmd.args(["--", "/bin/sh", "-c", command]);
    Ok((cmd, cage))
}

#[cfg(target_arch = "x86_64")]
const ARCH: u32 = 0xC000_003E;
#[cfg(target_arch = "aarch64")]
const ARCH: u32 = 0xC000_00B7;

/// Kernel rules: no sockets to other programs on this computer, or to Windows under WSL.
/// Pairs made with `socketpair` still work.
fn filter() -> Vec<u8> {
    const LOAD: u16 = 0x20;
    const EQUAL: u16 = 0x15;
    const AT_LEAST: u16 = 0x35;
    const RETURN: u16 = 0x06;
    const ALLOW: u32 = 0x7fff_0000;
    const REFUSE: u32 = 0x0005_0000 | libc::EPERM as u32;
    // Code, jump if true, jump if false, value. Jumps count from the next rule.
    let rules: [(u16, u8, u8, u32); 11] = [
        (LOAD, 0, 0, 4), // Architecture.
        (EQUAL, 0, 8, ARCH),
        (LOAD, 0, 0, 0), // System call.
        // The other numbering of x86-64 would go around these rules.
        (AT_LEAST, 6, 0, 0x4000_0000),
        // Can open sockets too.
        (EQUAL, 5, 0, libc::SYS_io_uring_setup as u32),
        (EQUAL, 0, 3, libc::SYS_socket as u32),
        (LOAD, 0, 0, 16), // First argument: the kind of socket.
        (EQUAL, 2, 0, libc::AF_UNIX as u32),
        (EQUAL, 1, 0, libc::AF_VSOCK as u32),
        (RETURN, 0, 0, ALLOW),
        (RETURN, 0, 0, REFUSE),
    ];
    let bytes = |(code, yes, no, value): (u16, u8, u8, u32)| {
        let mut rule = code.to_ne_bytes().to_vec();
        rule.extend([yes, no]);
        rule.extend(value.to_ne_bytes());
        rule
    };
    rules.into_iter().flat_map(bytes).collect()
}
