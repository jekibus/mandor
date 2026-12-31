//! Questions of Claude that can also be answered on the phone. Claude Code shows them on its screen
//! and starts this hook at the same time; whoever answers first counts.

use std::path::Path;

use serde_json::{Value, json};

use crate::ipc::{self, Request};

pub const TOOL: &str = "AskUserQuestion";

/// Waits until it is answered on the phone, or until Mandor sees that it is over.
pub fn ask(socket: &Path, leader: String, worker: String, input: &Value) -> Option<()> {
    let args = vec![ipc::ASK.into(), worker, input.to_string()];
    let answer = ipc::ask(socket, &Request { leader, args }).ok()?;
    let input: Value = serde_json::from_str(&answer).ok()?;
    println!("{}", decision(&input));
    Some(())
}

fn decision(input: &Value) -> Value {
    json!({"hookSpecificOutput": {
        "hookEventName": "PermissionRequest",
        "decision": {"behavior": "allow", "updatedInput": input},
    }})
}
