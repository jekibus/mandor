//! `mandor statusline`: sits between Claude Code and the user's own statusline.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

use crate::command::WORKER;
use crate::ipc::{self, LEADER, Request, SOCKET};

/// The statusline in this account's personal settings.
pub fn personal(config_dir: &Path) -> Option<Value> {
    let bytes = std::fs::read(config_dir.join("settings.json")).ok()?;
    let settings: Value = serde_json::from_slice(&bytes).ok()?;
    let line = settings.get("statusLine")?;
    line["command"].is_string().then(|| line.clone())
}

/// Leave the limit numbers with Mandor, then show the user's statusline as usual.
/// Never makes the session fail.
pub fn run() {
    let mut text = String::new();
    if std::io::stdin().read_to_string(&mut text).is_err() {
        return;
    }
    report(&text);
    // Workers have never loaded personal settings, so they have no statusline.
    if std::env::var_os(WORKER).is_none() {
        show(&text);
    }
}

fn report(text: &str) -> Option<()> {
    let data: Value = serde_json::from_str(text).ok()?;
    // Only what is needed. Conversation contents and folders are not included.
    let wanted = json!({
        "rate_limits": data["rate_limits"],
        "cost": { "total_cost_usd": data["cost"]["total_cost_usd"] },
    });
    let request = Request {
        leader: std::env::var(LEADER).unwrap_or_default(),
        args: vec![
            "limits".into(),
            std::env::var(WORKER).unwrap_or_default(),
            wanted.to_string(),
        ],
    };
    let socket = std::env::var_os(SOCKET)?;
    ipc::ask(Path::new(&socket), &request).ok().map(drop)
}

fn show(text: &str) -> Option<()> {
    let dir = PathBuf::from(std::env::var_os("CLAUDE_CONFIG_DIR")?);
    let line = personal(&dir)?;
    let mut child = Command::new("/bin/sh")
        .args(["-c", line["command"].as_str()?])
        .stdin(Stdio::piped())
        .spawn()
        .ok()?;
    let _ = child.stdin.take()?.write_all(text.as_bytes());
    child.wait().ok().map(drop)
}
