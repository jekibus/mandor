//! Claude Code settings that restrict leaders and workers.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::{Value, json};

use super::Repo;
use crate::question;

/// How a session reaches Mandor.
pub struct Link {
    pub socket: PathBuf,
    /// The `mandor` program, already quoted for the shell.
    pub program: String,
}

impl Link {
    pub fn new(socket: &Path) -> Result<Self> {
        let program = crate::process::program()?
            .to_string_lossy()
            .replace('\'', r"'\''");
        Ok(Self {
            socket: socket.to_path_buf(),
            program: format!("'{program}'"),
        })
    }

    /// The statusline goes through Mandor, so that account limits are recorded too. `personal` is
    /// the user's own, which is still shown.
    pub fn status_line(&self, personal: Option<Value>) -> Value {
        let mut line = personal.unwrap_or_else(|| json!({ "type": "command" }));
        line["command"] = json!(format!("{} statusline", self.program));
        line
    }

    /// Claude Code reports to Mandor when a worker starts, finishes, or needs an answer.
    /// `leader`: it also reports its plan.
    pub fn hooks(&self, leader: bool) -> Value {
        let command = format!("{} hook", self.program);
        let hook = json!([{ "hooks": [{ "type": "command", "command": command }] }]);
        // Waits for an answer from the phone, next to the question on the screen.
        let asks = format!("{}|{}", question::TOOL, question::PLAN);
        let ask = json!([{ "matcher": asks, "hooks": [
            { "type": "command", "command": command, "timeout": 7 * 24 * 60 * 60 }
        ] }]);
        // The user answered on the screen, which does not end the hook above.
        let files = if leader { "|Write|Edit" } else { "" };
        let answered = json!([{ "matcher": asks + files, "hooks": [
            { "type": "command", "command": command }
        ] }]);
        json!({
            "Stop": hook, "StopFailure": hook, "Notification": hook, "UserPromptSubmit": hook,
            "PermissionRequest": ask, "PostToolUse": answered,
        })
    }
}

/// Claude Code settings for a worker, passed with `--settings`.
/// `secrets` cannot be read.
pub fn settings(repo: &Repo, worktree: &Path, secrets: &[PathBuf]) -> Value {
    let own = [
        ".git",
        ".claude/settings.json",
        ".claude/settings.local.json",
        ".mcp.json",
    ];
    let mut locked = vec![repo.root.clone(), repo.git.clone()];
    locked.extend(own.iter().map(|name| worktree.join(name)));
    sandbox(&locked, secrets)
}

/// A leader only reads projects and worktrees, but may contact Mandor.
pub fn leader_settings(
    locked: &[PathBuf],
    readable: &[PathBuf],
    secrets: &[PathBuf],
    socket: &Path,
) -> Value {
    let mut value = sandbox(locked, secrets);
    // Ignored on Linux, where `ipc::mailbox` is used.
    value["sandbox"]["network"]["allowUnixSockets"] = json!([socket]);
    let read = readable
        .iter()
        .map(|p| format!("Read(/{}/**)", p.display()));
    value["permissions"]["allow"] = read.collect();
    value
}

/// Paths in `locked` cannot be written, `secrets` cannot be read, and GitHub cannot be reached.
fn sandbox(locked: &[PathBuf], secrets: &[PathBuf]) -> Value {
    // The prefix "//" means a path from the root of the disk.
    let full = |paths: &[PathBuf]| -> Vec<String> {
        paths.iter().map(|p| format!("/{}", p.display())).collect()
    };
    let (locked, secrets) = (full(locked), full(secrets));
    // Claude's own Read tool runs outside the sandbox.
    let reads = secrets
        .iter()
        .flat_map(|p| [format!("Read({p})"), format!("Read({p}/**)")]);
    let edits = locked
        .iter()
        .flat_map(|p| [format!("Edit({p})"), format!("Edit({p}/**)")]);
    json!({
        "sandbox": {
            "enabled": true,
            "failIfUnavailable": true,
            "allowUnsandboxedCommands": false,
            "autoAllowBashIfSandboxed": true,
            "filesystem": { "denyWrite": locked, "denyRead": secrets },
            "network": {
                "allowLocalBinding": true,
                "deniedDomains": ["github.com", "*.github.com", "*.githubusercontent.com"],
            },
        },
        "permissions": { "deny": edits.chain(reads).collect::<Vec<_>>() },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_main_repo_and_own_settings() {
        let repo = Repo {
            root: "/p".into(),
            git: "/p/.git".into(),
        };
        let value = settings(&repo, Path::new("/w"), &["/s/gh".into()]);
        let locked = value["sandbox"]["filesystem"]["denyWrite"].to_string();
        for path in [
            "//p",
            "//p/.git",
            "//w/.git",
            "//w/.claude/settings.local.json",
        ] {
            assert!(locked.contains(&format!("\"{path}\"")), "{path}");
        }
        assert_eq!(value["sandbox"]["allowUnsandboxedCommands"], false);
        assert_eq!(
            value["sandbox"]["filesystem"]["denyRead"],
            json!(["//s/gh"])
        );
        assert!(
            value["permissions"]["deny"]
                .to_string()
                .contains("Read(//s/gh/**)")
        );
        let leader = leader_settings(&["/w".into()], &["/w".into()], &[], Path::new("/s"));
        assert_eq!(leader["permissions"]["allow"], json!(["Read(//w/**)"]));
        let deny = leader["permissions"]["deny"].to_string();
        assert!(deny.contains("Edit(//w/**)"), "read only");
        assert!(
            value["permissions"]["deny"]
                .to_string()
                .contains("Edit(//p/**)")
        );
    }
}
