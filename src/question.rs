//! Questions of Claude that can also be answered on the phone. Claude Code shows them on its screen
//! and starts this hook at the same time; whoever answers first counts.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde_json::{Value, json};

use crate::ipc::{self, Request};

pub const TOOL: &str = "AskUserQuestion";
/// Claude's plan mode asks whether its plan is good.
pub const PLAN: &str = "ExitPlanMode";
/// The user's note on a plan that is not good yet, in the answer of Mandor.
pub const DENY: &str = "deny";
/// Outside plan mode, a leader writes its plan to a file with this name.
pub const PLAN_FILE: &str = "plan-for-review.md";
/// The most bytes of a plan.
const LONGEST: u64 = 200_000;

/// Waits until it is answered on the phone, or until Mandor sees that it is over.
pub fn ask(socket: &Path, leader: String, worker: String, input: &Value) -> Option<()> {
    let args = vec![ipc::ASK.into(), worker, input.to_string()];
    let answer = ipc::ask(socket, &Request { leader, args }).ok()?;
    let input: Value = serde_json::from_str(&answer).ok()?;
    println!("{}", decision(&input));
    Some(())
}

/// The plan in the file that was just written. `None` if it is another file.
pub fn plan(input: &Value) -> Option<String> {
    let path = Path::new(input["file_path"].as_str()?);
    let own = path.file_name().is_some_and(|name| name == PLAN_FILE);
    let file = File::open(path).ok().filter(|_| own)?;
    let mut bytes = Vec::new();
    file.take(LONGEST).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn decision(input: &Value) -> Value {
    let decision = match input[DENY].as_str() {
        Some(note) => json!({"behavior": "deny", "message": note}),
        None => {
            let mut allow = json!({"behavior": "allow", "updatedInput": input});
            if input["plan"].is_string() {
                // As the first answer in its dialog. Without it Claude asks before every edit.
                allow["updatedPermissions"] =
                    json!([{"type": "setMode", "mode": "auto", "destination": "session"}]);
            }
            allow
        }
    };
    json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": decision}})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decides_about_plans() {
        let made = |input: Value| decision(&input)["hookSpecificOutput"]["decision"].clone();
        let yes = made(json!({"plan": "1. do it"}));
        assert_eq!(yes["updatedInput"]["plan"], "1. do it");
        assert_eq!(yes["updatedPermissions"][0]["mode"], "auto");
        assert_eq!(
            made(json!({"answers": {}}))["updatedPermissions"],
            Value::Null
        );
        let no = made(json!({"deny": "only step 1"}));
        assert_eq!(no, json!({"behavior": "deny", "message": "only step 1"}));
    }

    #[test]
    fn only_reads_the_plan() {
        let dir = crate::tests::temp_dir();
        let (own, other) = (dir.join(PLAN_FILE), dir.join("other.md"));
        std::fs::write(&own, "1. do it").unwrap();
        std::fs::write(&other, "secret").unwrap();
        assert_eq!(plan(&json!({"file_path": own})).unwrap(), "1. do it");
        assert!(plan(&json!({"file_path": other})).is_none());
        assert!(plan(&json!({})).is_none());
    }
}
