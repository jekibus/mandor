//! Calls to the Telegram Bot API with `curl`, which macOS and Linux already have.

use std::io::Write;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

pub const SERVER: &str = "https://api.telegram.org";

#[derive(Clone)]
pub struct Api {
    pub server: String,
    pub token: String,
}

#[derive(Debug, Default)]
pub struct Failure {
    pub text: String,
    /// Try again after so many seconds.
    pub wait: Option<u64>,
    /// The group got another number, because it became a supergroup.
    pub moved: Option<i64>,
}

/// Something that happened in a group.
#[derive(Debug, PartialEq)]
pub enum Update {
    /// `/start <code>`, sent by Telegram when the bot is added through a link.
    Start {
        code: String,
        chat: i64,
        title: String,
        from: Option<i64>,
    },
    Press {
        id: String,
        chat: i64,
        message: i64,
        from: i64,
        data: String,
    },
    /// An answer to one of our messages.
    Reply {
        chat: i64,
        message: i64,
        from: Option<i64>,
        text: String,
    },
    Moved(i64, i64),
}

/// The form of a token, so that nothing else ends up in the address.
pub fn check(token: &str) -> Result<()> {
    let safe = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    match token.split_once(':') {
        Some((id, key))
            if !id.is_empty()
                && id.chars().all(|c| c.is_ascii_digit())
                && key.len() >= 20
                && key.chars().all(safe) =>
        {
            Ok(())
        }
        _ => bail!("this is not a bot token, it looks like 123456:ABC-DEF…"),
    }
}

/// A value in a `curl` config file.
fn quote(text: &str) -> String {
    let text = text.replace('\\', r"\\").replace('"', "\\\"");
    format!("\"{}\"", text.replace('\n', r"\n").replace('\r', r"\r"))
}

impl Api {
    pub fn call(&self, method: &str, body: &Value) -> Result<Value, Failure> {
        // `getUpdates` waits on the other side.
        let wait = body["timeout"].as_u64().unwrap_or(0) + 20;
        let text = self.curl(method, body, wait).map_err(|e| Failure {
            text: format!("{e:#}").replace(&self.token, "…"),
            ..Failure::default()
        })?;
        let mut answer: Value = serde_json::from_str(&text).unwrap_or_default();
        if answer["ok"] == true {
            return Ok(answer["result"].take());
        }
        let why = answer["description"]
            .as_str()
            .unwrap_or("Telegram did not answer");
        Err(Failure {
            text: why.into(),
            wait: answer["parameters"]["retry_after"].as_u64(),
            moved: answer["parameters"]["migrate_to_chat_id"].as_i64(),
        })
    }

    /// The address holds the token, so it goes through stdin: others can see the arguments of a
    /// program.
    fn curl(&self, method: &str, body: &Value, wait: u64) -> Result<String> {
        let config = format!(
            "url = {}\nheader = \"Content-Type: application/json\"\ndata-raw = {}\n",
            quote(&format!("{}/bot{}/{method}", self.server, self.token)),
            quote(&body.to_string()),
        );
        let mut curl = Command::new("curl");
        // Without the settings of the user.
        curl.args(["-q", "-sS", "--connect-timeout", "10", "--max-time"]);
        curl.arg(wait.to_string()).args(["-K", "-"]);
        curl.current_dir("/")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let mut child = curl
            .stderr(Stdio::piped())
            .spawn()
            .context("cannot run curl")?;
        let mut input = child.stdin.take().context("no input")?;
        input.write_all(config.as_bytes())?;
        drop(input);
        let out = child.wait_with_output()?;
        if !out.status.success() {
            bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// What happened since `offset`, and the next one. The first time everything older is skipped,
    /// so that a button that was pressed while Mandor was closed does nothing.
    pub fn updates(&self, offset: Option<i64>) -> Result<(Vec<Update>, i64), Failure> {
        let body = json!({
            "offset": offset.unwrap_or(-1),
            "timeout": if offset.is_some() { 50 } else { 0 },
            "allowed_updates": ["message", "callback_query"],
        });
        let result = self.call("getUpdates", &body)?;
        let all = result.as_array().cloned().unwrap_or_default();
        let last = all.iter().filter_map(|u| u["update_id"].as_i64()).max();
        let next = last.map_or(offset.unwrap_or(0), |id| id + 1);
        let new = match offset {
            Some(_) => all.iter().filter_map(read).collect(),
            None => Vec::new(),
        };
        Ok((new, next))
    }
}

fn read(update: &Value) -> Option<Update> {
    let press = &update["callback_query"];
    if press.is_object() {
        return Some(Update::Press {
            id: press["id"].as_str()?.into(),
            chat: press["message"]["chat"]["id"].as_i64()?,
            message: press["message"]["message_id"].as_i64()?,
            from: press["from"]["id"].as_i64()?,
            data: press["data"].as_str()?.into(),
        });
    }
    let message = &update["message"];
    let chat = message["chat"]["id"].as_i64()?;
    if let Some(to) = message["migrate_to_chat_id"].as_i64() {
        return Some(Update::Moved(chat, to));
    }
    let text = message["text"].as_str()?.trim();
    // An anonymous admin writes in the name of the group, so nobody knows who it is.
    let from = message["from"]["id"].as_i64();
    let from = from.filter(|_| message["sender_chat"].is_null());
    if let Some(rest) = text.strip_prefix("/start") {
        let code = rest.split_whitespace().last()?.to_string();
        let kind = message["chat"]["type"].as_str()?;
        return matches!(kind, "group" | "supergroup").then(|| Update::Start {
            code,
            chat,
            title: message["chat"]["title"].as_str().unwrap_or("group").into(),
            from,
        });
    }
    Some(Update::Reply {
        chat,
        message: message["reply_to_message"]["message_id"].as_i64()?,
        from,
        text: text.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_updates() {
        let start = json!({"message": {"text": "/start@my_bot abc", "from": {"id": 7},
            "chat": {"id": -5, "type": "group", "title": "Shop"}}});
        let want = Update::Start {
            code: "abc".into(),
            chat: -5,
            title: "Shop".into(),
            from: Some(7),
        };
        assert_eq!(read(&start), Some(want));
        let mut hidden = start.clone();
        hidden["message"]["sender_chat"] = json!({"id": -5});
        assert!(matches!(
            read(&hidden),
            Some(Update::Start { from: None, .. })
        ));
        let mut private = start;
        private["message"]["chat"]["type"] = json!("private");
        assert_eq!(read(&private), None);
        // Other talk in the group is not looked at.
        let talk = json!({"message": {"text": "hello", "from": {"id": 7}, "chat": {"id": -5}}});
        assert_eq!(read(&talk), None);
    }

    #[test]
    fn checks_tokens() {
        assert!(check("123456:ABCdefGHIjklMNOpqrSTU_-").is_ok());
        for bad in [
            "",
            "abc",
            "12:short",
            "12:ABCdefGHIjklMNOpqrSTU/../x",
            "x:ABCdefGHIjklMNOpqrSTU",
        ] {
            assert!(check(bad).is_err(), "{bad}");
        }
    }
}
