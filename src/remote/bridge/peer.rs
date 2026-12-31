//! Which program is at the other end of a connection on this computer. Everyone on a shared
//! computer can reach its loopback address, also from Windows and from other systems in WSL.

use std::net::TcpStream;

#[cfg(not(target_os = "linux"))]
pub fn allowed(_: &TcpStream) -> bool {
    false
}

/// Only programs of this user that run in the vault, if there is one.
#[cfg(target_os = "linux")]
pub fn allowed(stream: &TcpStream) -> bool {
    linux::allowed(
        stream,
        crate::vault::exists().then_some(crate::vault::OUTSIDE),
    )
}

#[cfg(target_os = "linux")]
mod linux {
    use std::fs;
    use std::net::{SocketAddr, TcpStream};
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    /// `name`: a variable that the program or one that started it must have.
    pub fn allowed(stream: &TcpStream, name: Option<&str>) -> bool {
        let (Ok(peer), Ok(own)) = (stream.peer_addr(), stream.local_addr()) else {
            return false;
        };
        let table = fs::read_to_string("/proc/net/tcp").unwrap_or_default();
        let user = unsafe { libc::getuid() };
        let Some(inode) = socket(&table, peer, own, user) else {
            return false;
        };
        let Some(pid) = owner(&format!("socket:[{inode}]"), user) else {
            // Not visible from here, so it is in another system.
            return false;
        };
        name.is_none_or(|name| started_with(pid, name))
    }

    /// The socket of this user that is connected from `from` to `to`.
    fn socket(table: &str, from: SocketAddr, to: SocketAddr, user: u32) -> Option<String> {
        let hex = |address: SocketAddr| match address {
            SocketAddr::V4(a) => {
                let ip = u32::from_ne_bytes(a.ip().octets());
                Some(format!("{ip:08X}:{:04X}", a.port()))
            }
            SocketAddr::V6(_) => None,
        };
        let (from, to) = (hex(from)?, hex(to)?);
        table.lines().find_map(|line| {
            let part: Vec<_> = line.split_whitespace().collect();
            let same = part.len() > 9 && part[1] == from && part[2] == to;
            (same && part[7] == user.to_string() && part[9] != "0").then(|| part[9].to_string())
        })
    }

    fn owner(socket: &str, user: u32) -> Option<u32> {
        let all = fs::read_dir("/proc").ok()?.flatten();
        let mut own = all.filter_map(|e| {
            let pid = e.file_name().to_str()?.parse::<u32>().ok()?;
            (e.metadata().ok()?.uid() == user).then_some(pid)
        });
        own.find(|pid| {
            let files = fs::read_dir(format!("/proc/{pid}/fd"))
                .into_iter()
                .flatten();
            let mut links = files.flatten().filter_map(|f| fs::read_link(f.path()).ok());
            links.any(|link| link == Path::new(socket))
        })
    }

    /// Some programs, such as browsers, overwrite their own variables.
    fn started_with(mut pid: u32, name: &str) -> bool {
        for _ in 0..64 {
            let vars = fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
            let start = format!("{name}=");
            if vars
                .split(|b| *b == 0)
                .any(|v| v.starts_with(start.as_bytes()))
            {
                return true;
            }
            let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
            // The name before it can hold spaces and brackets.
            let after = stat.rsplit_once(')').map(|(_, rest)| rest);
            let parent = after.and_then(|rest| rest.split_whitespace().nth(1)?.parse().ok());
            match parent {
                Some(parent) if parent > 1 => pid = parent,
                _ => return false,
            }
        }
        false
    }

    #[cfg(test)]
    mod tests {
        use std::net::TcpListener;

        use super::*;

        #[test]
        fn knows_the_program_at_the_other_end() {
            let door = TcpListener::bind("127.0.0.1:0").unwrap();
            let _client = TcpStream::connect(door.local_addr().unwrap()).unwrap();
            let (stream, _) = door.accept().unwrap();
            assert!(allowed(&stream, None));
            assert!(allowed(&stream, Some("PATH")));
            assert!(!allowed(&stream, Some("MANDOR_NOT_SET")));
            // Of another user, or not listed at all.
            let table = fs::read_to_string("/proc/net/tcp").unwrap();
            let (peer, own) = (stream.peer_addr().unwrap(), stream.local_addr().unwrap());
            assert!(socket(&table, peer, own, u32::MAX).is_none());
            assert!(socket("", peer, own, 0).is_none());
        }
    }
}
