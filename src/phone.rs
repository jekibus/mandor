//! News and decisions on the user's phone, through a Telegram bot. Each project can have its own
//! group. Without `buttons`, a group only gets how many things wait and of which kind.

pub mod api;
pub mod parts;
pub mod popup;
pub mod quiz;

use crate::language::say;
use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The most letters in one message. Telegram allows 4096.
const LONG: usize = 3500;

/// A Telegram group for one project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub chat: i64,
    pub title: String,
    /// The Telegram user who connected it. Buttons only work for this one.
    pub owner: i64,
    /// Also send titles, tasks, and questions, with buttons to decide.
    #[serde(default)]
    pub buttons: bool,
    /// Also approve new commands there.
    #[serde(default)]
    pub commands: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub token: String,
    /// Username of the bot.
    #[serde(default)]
    pub bot: String,
    #[serde(default)]
    pub groups: BTreeMap<PathBuf, Group>,
}

/// In a folder of its own, because leaders and workers may not read anything in it.
pub fn folder(base: &Path) -> PathBuf {
    base.join("phone")
}

impl Config {
    pub fn load(base: &Path) -> Self {
        let text = fs::read_to_string(folder(base).join("telegram.json")).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self, base: &Path) -> Result<()> {
        let dir = folder(base);
        let mut make = DirBuilder::new();
        make.recursive(true).mode(0o700).create(&dir)?;
        let (file, temp) = (dir.join("telegram.json"), dir.join("telegram.tmp"));
        let mut open = OpenOptions::new();
        let open = open.write(true).create(true).truncate(true).mode(0o600);
        let mut out = open.open(&temp)?;
        out.write_all(&serde_json::to_vec_pretty(self)?)?;
        fs::rename(&temp, &file).context("cannot save the phone settings")
    }
}

/// What a message shows. Buttons are a label and what comes back when it is pressed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub text: String,
    pub buttons: Vec<Vec<(String, String)>>,
}

impl View {
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            buttons: Vec::new(),
        }
    }

    /// Nothing is left to decide.
    pub fn closed(&self, why: &str) -> Self {
        Self::plain(format!("{}\n\n{why}", clip(&self.text, LONG)))
    }

    pub fn body(&self, chat: i64) -> Value {
        let button = |(text, data): &(String, String)| json!({"text": text, "callback_data": data});
        let row = |row: &Vec<_>| row.iter().map(button).collect::<Vec<_>>();
        let rows: Vec<_> = self.buttons.iter().map(row).collect();
        json!({
            "chat_id": chat,
            "text": clip(&self.text, LONG + 200),
            "link_preview_options": {"is_disabled": true},
            "reply_markup": {"inline_keyboard": rows},
        })
    }
}

/// Unlike `text::clip` this keeps line breaks.
pub fn clip(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}

/// What a proposal says without its code: the text around the changes, and how much changed.
pub fn without_code(text: &str) -> String {
    let (mut files, mut plus, mut minus, mut code) = (0, 0, 0, false);
    let mut kept: Vec<&str> = Vec::new();
    for line in text.lines() {
        if line.starts_with("diff --git ") {
            (files, code) = (files + 1, true);
        } else if line.starts_with("━━ ") {
            code = false;
        }
        match code {
            false => kept.push(line),
            true if line.starts_with("+++ ") || line.starts_with("--- ") => {}
            true if line.starts_with('+') => plus += 1,
            true if line.starts_with('-') => minus += 1,
            true => {}
        }
    }
    let mut out = kept.join("\n").trim().to_string();
    if files > 0 {
        out += &say!("\n\n{} files, +{} -{}", files, plus, minus);
    }
    out
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn leaves_out_code() {
        let text = "fix: totals\n\ndiff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-secret\n+other\n\
                    ━━ Commit 2 of 2 ━━\ndocs\n\ndiff --git a/y b/y\n+line";
        let short = without_code(text);
        assert!(!short.contains("secret") && !short.contains("a/x"));
        assert!(short.contains("fix: totals") && short.contains("docs"));
        assert!(short.ends_with("2 files, +2 -1"), "{short}");
    }

    #[test]
    fn settings_are_private() {
        let base = crate::tests::temp_dir();
        let config = Config {
            token: "1:a".into(),
            ..Config::default()
        };
        config.save(&base).unwrap();
        assert_eq!(Config::load(&base).token, "1:a");
        let mode = |path: PathBuf| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(folder(&base)), 0o700);
        assert_eq!(mode(folder(&base).join("telegram.json")), 0o600);
    }
}
