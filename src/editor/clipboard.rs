//! The laptop's clipboard. Without one, Mandor's own memory is used.

use std::sync::Mutex;

static LAST: Mutex<String> = Mutex::new(String::new());

pub fn copy(text: &str) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = text.into();
    system::copy(text);
}

pub fn paste() -> String {
    let last = || LAST.lock().unwrap_or_else(|e| e.into_inner()).clone();
    system::paste().unwrap_or_else(last)
}

#[cfg(all(target_os = "macos", not(test)))]
mod system {
    use std::io::Write;
    use std::process::{Command, Stdio};

    /// Without this, letters outside ASCII are garbled.
    const UTF8: (&str, &str) = ("LC_CTYPE", "UTF-8");

    pub fn copy(text: &str) {
        let child = Command::new("/usr/bin/pbcopy")
            .env(UTF8.0, UTF8.1)
            .stdin(Stdio::piped())
            .spawn();
        if let Ok(mut child) = child {
            if let Some(mut input) = child.stdin.take() {
                let _ = input.write_all(text.as_bytes());
            }
            let _ = child.wait();
        }
    }

    pub fn paste() -> Option<String> {
        let mut command = Command::new("/usr/bin/pbpaste");
        let out = command.env(UTF8.0, UTF8.1).output().ok()?;
        out.status.success().then_some(())?;
        String::from_utf8(out.stdout).ok()
    }
}

/// Goes to the clipboard of the computer that shows this Mandor, if there is one.
/// Tests must not touch the user's clipboard.
#[cfg(any(not(target_os = "macos"), test))]
mod system {
    use crate::remote::news::{News, tell};

    pub fn copy(text: &str) {
        if cfg!(not(test)) {
            tell(&News::Copy(text.into()));
        }
    }

    pub fn paste() -> Option<String> {
        None
    }
}
