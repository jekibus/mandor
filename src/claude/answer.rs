//! The last answer in a conversation, for a session that has not answered since Mandor opened.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde_json::Value;

use super::{data_dir, last_conversation};

/// Conversations can be many megabytes, and the last answer is at the end.
const TAIL: u64 = 1024 * 1024;

pub fn last_answer(home: &Path, account: &str, cwd: &Path) -> Option<String> {
    let id = last_conversation(home, account, cwd)?;
    let file = data_dir(home, account, cwd).join(format!("{id}.jsonl"));
    let mut file = File::open(file).ok()?;
    let size = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(TAIL))).ok()?;
    let mut bytes = Vec::new();
    file.take(TAIL).read_to_end(&mut bytes).ok()?;
    // The first line can be cut in the middle, and is then skipped as unreadable.
    let text = String::from_utf8_lossy(&bytes);
    text.lines().rev().find_map(answer)
}

fn answer(line: &str) -> Option<String> {
    let line: Value = serde_json::from_str(line).ok()?;
    // Subagents write here too.
    if line["type"] != "assistant" || line["isSidechain"] == true {
        return None;
    }
    let parts = line["message"]["content"].as_array()?.iter();
    let texts: Vec<_> = parts.filter_map(|p| p["text"].as_str()).collect();
    let text = texts.join("\n");
    (!text.trim().is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_last_written_answer() {
        let home = crate::tests::temp_dir().canonicalize().unwrap();
        let cwd = home.join("work");
        std::fs::create_dir_all(&cwd).unwrap();
        assert_eq!(last_answer(&home, "job", &cwd), None);
        let dir = data_dir(&home, "job", &cwd);
        std::fs::create_dir_all(&dir).unwrap();
        let say = |side: bool, part: &str| {
            format!(
                r#"{{"type":"assistant","isSidechain":{side},"message":{{"content":[{part}]}}}}"#
            )
        };
        let lines = [
            r#"{"type":"user"}"#.to_string(),
            say(false, r#"{"type":"text","text":"old"}"#),
            say(false, r#"{"type":"text","text":"done"}"#),
            say(false, r#"{"type":"tool_use","name":"Read"}"#),
            say(true, r#"{"type":"text","text":"subagent"}"#),
        ];
        std::fs::write(dir.join("a.jsonl"), lines.join("\n")).unwrap();
        assert_eq!(last_answer(&home, "job", &cwd).as_deref(), Some("done"));
    }
}
