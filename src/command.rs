//! The commands `mandor worker …`, `check …`, `issue …`, `pr …`, `release …`, `run …`, `gh …`, and `fetch` for the leader, and `mandor hook` for reports from workers.

use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::delivery::{self, Plan};
use crate::github::{self, Assign, Look};
use crate::ipc::{self, LEADER, Request, SOCKET};
use crate::question;
use crate::run::{self, Wish};
use crate::store::Task;

/// Worker ID, only given to worker sessions.
pub const WORKER: &str = "MANDOR_WORKER";

#[derive(Debug, PartialEq)]
pub enum Command {
    /// Worker ID or empty for the leader, the question, and its connection.
    Ask(String, serde_json::Value, String),
    /// It was answered on the screen.
    /// The leader wrote its plan, for the user to agree with.
    LeaderPlan(String),
    AskOver(String),
    New(Task),
    List,
    Read(String),
    Send(String, String),
    Stop(String),
    Wait,
    Commit {
        name: String,
        message: String,
        /// Empty means all changes.
        files: Vec<String>,
        /// Without the project check, with the user's permission.
        skip: bool,
    },
    /// Project name, and its check command. Empty turns it off.
    Check(String, Option<String>),
    Sync(String),
    /// Worker name, and the branch it goes on with.
    Branch(String, String),
    Push(String),
    Pr {
        name: String,
        title: String,
        body: String,
    },
    /// Commits, the push, and the PR in one proposal.
    Deliver(String, Plan),
    Status(String),
    /// Get the latest remote branches of this project.
    Fetch(String),
    /// Read GitHub. The project name, and what to read.
    Look(String, Look),
    /// Move issues of this project on their board.
    Move(String, github::Request),
    /// Propose a new issue in this project.
    Issue(String, github::Draft),
    /// Propose a change of an issue, PR, or release in this project.
    Change(String, github::Change),
    /// Save the pictures of an issue or PR of this project.
    Images(String, u64),
    /// Commands of this project that the user approved.
    Run(String, Wish),
    /// Worker ID (empty for a leader), and the limit numbers from the statusline.
    Limits(String, String),
    /// Worker ID, event name, and its message.
    Hook(String, String, String),
}

pub fn parse(args: &[String]) -> Result<Command> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let own = |text: &str| text.to_string();
    Ok(match words[..] {
        ["worker", "new", ref rest @ ..] => Command::New(task(rest)?),
        ["worker", "list"] => Command::List,
        ["issue", "new", ref rest @ ..] => {
            let (project, draft) = github::Draft::parse(rest)?;
            Command::Issue(project, draft)
        }
        ["issue" | "pr", verb, ..] if github::is_change(verb) => {
            let (project, change) = github::parse_change(&words)?;
            Command::Change(project, change)
        }
        ["release" | "pr", "new", ..] => {
            let (project, change) = github::parse_change(&words)?;
            Command::Change(project, change)
        }
        ["issue" | "pr", "images", number, "--project", project] => {
            let number = number.trim_start_matches('#').parse();
            Command::Images(own(project), number.context("invalid number")?)
        }
        ["worker", "wait"] => Command::Wait,
        ["worker", "read", name] => Command::Read(own(name)),
        ["worker", "stop", name] => Command::Stop(own(name)),
        ["worker", "send", name, text] => Command::Send(own(name), own(text)),
        ["worker", "sync", name] => Command::Sync(own(name)),
        ["worker", "branch", name, "--branch", branch] => Command::Branch(own(name), own(branch)),
        ["worker", "push", name] => Command::Push(own(name)),
        ["worker", "deliver", name, plan] => Command::Deliver(own(name), delivery::parse(plan)?),
        ["worker", "pr-status", name] => Command::Status(own(name)),
        [
            "worker",
            "commit",
            name,
            ref files @ ..,
            "--message",
            message,
        ] => {
            let skip = files.first() == Some(&"--no-check");
            Command::Commit {
                name: own(name),
                message: own(message),
                files: files_of(&files[usize::from(skip)..])?,
                skip,
            }
        }
        ["check", "set", "--project", project, "--command", check] => {
            Command::Check(own(project), Some(own(check)))
        }
        ["check", "off", "--project", project] => Command::Check(own(project), None),
        ["worker", "pr", name, "--title", title, "--body", body] => Command::Pr {
            name: own(name),
            title: own(title),
            body: own(body),
        },
        [
            kind @ ("issue" | "pr"),
            "list",
            "--project",
            project,
            ref rest @ ..,
        ] => {
            let query = match rest {
                [] => String::new(),
                ["--search", query] => own(query),
                _ => bail!("use: {kind} list --project <folder> [--search <text>]"),
            };
            let look = if kind == "pr" {
                Look::Prs
            } else {
                Look::Issues
            };
            Command::Look(own(project), look(query))
        }
        [
            "issue",
            "move",
            numbers,
            "--project",
            project,
            "--to",
            status,
            ref assign @ ..,
        ] if !status.trim().is_empty() => {
            let numbers = github::numbers(numbers)?;
            let assign = match assign {
                [] => Assign::No,
                ["--assign", "me"] => Assign::Me,
                ["--assign", "also-me"] => Assign::AlsoMe,
                _ => bail!(
                    "use: issue move <numbers> --project <folder> --to <status> [--assign me]"
                ),
            };
            let request = github::Request {
                numbers,
                status: own(status),
                assign,
            };
            Command::Move(own(project), request)
        }
        [kind @ ("issue" | "pr"), verb, number, "--project", project] => {
            let look: fn(u64) -> Look = match (kind, verb) {
                ("issue", "read") => Look::Issue,
                ("pr", "read") => Look::Pr,
                ("pr", "diff") => |n| Look::Diff(n, None),
                ("pr", "log") => Look::Log,
                _ => bail!("unknown command: {kind} {verb}"),
            };
            let number = number.trim_start_matches('#').parse();
            Command::Look(own(project), look(number.context("invalid number")?))
        }
        ["pr", "diff", number, "--project", project, "--file", file] => {
            let number = number.parse().context("invalid number")?;
            Command::Look(own(project), Look::Diff(number, Some(own(file))))
        }
        ["run", ref rest @ ..] => {
            let (project, wish) = run::parse(rest)?;
            Command::Run(project, wish)
        }
        ["fetch", "--project", project] => Command::Fetch(own(project)),
        ["gh", "--project", project, ..] => {
            let args = args[3..].to_vec();
            github::check_read(&args)?;
            Command::Look(own(project), Look::Gh(args))
        }
        ["limits", id, data] => Command::Limits(own(id), own(data)),
        [ipc::ASK, worker, input, id] => {
            let input = serde_json::from_str(input).context("invalid question")?;
            Command::Ask(own(worker), input, own(id))
        }
        ["plan", text] => Command::LeaderPlan(own(text)),
        [ipc::ASK_OVER, id] => Command::AskOver(own(id)),
        ["hook", id, event, text] => Command::Hook(own(id), own(event), own(text)),
        _ => bail!("wrong command or arguments, run `mandor --help` for the current guide"),
    })
}

fn files_of(args: &[&str]) -> Result<Vec<String>> {
    let file = |pair: &[&str]| match *pair {
        ["--file", name] if !name.is_empty() => Ok(name.to_string()),
        _ => bail!("files must be given as --file <path>"),
    };
    args.chunks(2).map(file).collect()
}

fn task(args: &[&str]) -> Result<Task> {
    let mut task = Task::default();
    for pair in args.chunks(2) {
        let [flag, value] = *pair else {
            bail!("{} has no value", pair[0]);
        };
        let value = value.to_string();
        match flag {
            "--project" => task.project = value,
            "--name" => task.name = value,
            "--account" => task.account = Some(value),
            "--branch" => task.branch = Some(value),
            "--base" => task.base = Some(value),
            "--pr" => {
                let number = value.trim_start_matches('#').parse();
                task.pr = Some(number.context("invalid number")?);
            }
            "--issue" => {
                let numbers = match value.as_str() {
                    "none" => Vec::new(),
                    list => github::numbers(list)?,
                };
                task.issues.get_or_insert_default().extend(numbers);
            }
            "--issue-project" => task.issue_project = Some(value),
            "--task" => task.prompt = value,
            _ => bail!("unknown option {flag}"),
        }
    }
    if task.issues.is_none() && task.pr.is_none() {
        bail!(
            "say which GitHub issues this worker works on, for example --issue 12,15, or --issue \
none. Add --issue-project <folder> if the issues are in another project than --project"
        );
    }
    Ok(task)
}

/// Run from inside a leader session. A trailing "-" means the text comes from stdin.
pub fn worker(mut args: Vec<String>) -> Result<()> {
    let hint = "this command only works for a leader inside Mandor";
    let leader = std::env::var(LEADER).context(hint)?;
    let socket = std::env::var_os(SOCKET).context(hint)?;
    if args.last().is_some_and(|a| a == "-") {
        args.pop();
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text)?;
        args.push(text);
    }
    parse(&args)?;
    let request = Request { leader, args };
    #[cfg(target_os = "linux")]
    if let Some(folder) = std::env::var_os(ipc::mailbox::MAILBOX) {
        println!("{}", ipc::mailbox::ask(Path::new(&folder), &request)?);
        return Ok(());
    }
    println!("{}", ipc::ask(Path::new(&socket), &request)?);
    Ok(())
}

/// Called by the Claude Code of leaders and workers. Never makes the session fail.
pub fn hook() -> Option<()> {
    // A leader has no worker ID, so it is recognised by its name.
    let id = std::env::var(WORKER).unwrap_or_default();
    let leader = std::env::var(LEADER).unwrap_or_default();
    let socket = std::env::var_os(SOCKET)?;
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).ok()?;
    let data: serde_json::Value = serde_json::from_str(&text).ok()?;
    let event = data["hook_event_name"].as_str()?;
    // Only a reminder that the worker has been idle since it finished.
    if data["notification_type"] == "idle_prompt" {
        return None;
    }
    if event == "PermissionRequest" {
        let asks = [question::TOOL, question::PLAN].contains(&data["tool_name"].as_str()?);
        let ask = || question::ask(Path::new(&socket), leader, id, &data["tool_input"]);
        return asks.then(ask).flatten();
    }
    if ["Write", "Edit"].contains(&data["tool_name"].as_str().unwrap_or_default()) {
        let args = vec!["plan".into(), question::plan(&data["tool_input"])?];
        let request = Request { leader, args };
        return ipc::ask(Path::new(&socket), &request).ok().map(drop);
    }
    let message = data["last_assistant_message"].as_str();
    let message = message.or(data["message"].as_str()).unwrap_or_default();
    // The type is written first, for example "rate_limit: ...".
    let message = &match data["error"].as_str() {
        Some(kind) if event == "StopFailure" => format!("{kind}: {message}"),
        _ => message.to_string(),
    };
    let request = Request {
        leader,
        args: ["hook", &id, event, message].map(String::from).to_vec(),
    };
    ipc::ask(Path::new(&socket), &request).ok().map(drop)
}

/// Instructions for a worker, added to the system prompt.
pub const WORKER_GUIDE: &str = "You are a worker in Mandor, working in your own git worktree. \
Commit, push, and PR are blocked on purpose: do not try them, and do not suggest that the user \
runs them. Leave your changes uncommitted. Between two messages Mandor may commit them or switch your \
folder to another branch, so look at the files again before you go on. Do not use `$?` in shell commands: it makes Claude \
Code ask the user for permission, and the tool already reports failures. End with a short summary: what you changed, the test \
results, and any remaining problems. The summary is sent to the leader. Reply in the language of the task. \
Write code comments, docs, and app text in the language the task asks for, or else the one the \
project already uses.";

/// Instructions for a leader, added to the system prompt. `memories` are the memory folders
/// of its projects.
pub fn guide(program: &str, memories: &[PathBuf]) -> String {
    let mut text = crate::language::current()
        .buttons(include_str!("leader.md"))
        .replace("MANDOR", program);
    if !memories.is_empty() {
        text += "\nProject memory. Read MEMORY.md in these folders before assigning tasks:\n";
        for dir in memories {
            text += &format!("- {}\n", dir.display());
        }
        text += "One project can have several folders, one per account of the user. All of them \
count, whichever account you run on. Only read them. If two notes contradict each other, follow the \
one whose file was changed last, and ask the user if it is still unclear which one is right.\n";
    }
    text
}

/// The guide of this version, for leaders whose conversation was made with an older one.
pub fn latest_guide() -> Result<String> {
    let base = crate::vault::base()?;
    if let Ok(store) = crate::store::Store::load(&base, &base) {
        crate::language::set(store.language());
    }
    let link = crate::worker::Link::new(Path::new(""))?;
    Ok(guide(&link.program, &[]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_worker_commands() {
        let parse = |text: &str| {
            let args: Vec<String> = text.split(' ').map(String::from).collect();
            parse(&args)
        };
        let task = Task {
            project: "shop".into(),
            name: "login".into(),
            prompt: "--fix".into(),
            issues: Some(vec![12, 15]),
            issue_project: Some("web".into()),
            ..Task::default()
        };
        let line = "worker new --project shop --name login --issue #12,15 --issue-project web --task --fix";
        assert_eq!(parse(line).unwrap(), Command::New(task));
        let line = "worker new --project shop --name login --task x";
        assert!(
            parse(line)
                .unwrap_err()
                .to_string()
                .contains("--issue none")
        );
        assert_eq!(parse("worker wait").unwrap(), Command::Wait);
        let branch = Command::Branch("login".into(), "fix/15".into());
        let line = "worker branch login --branch fix/15";
        assert_eq!(parse(line).unwrap(), branch);
        let look = |look| Command::Look("shop".into(), look);
        let line = "issue read #12 --project shop";
        assert_eq!(parse(line).unwrap(), look(Look::Issue(12)));
        let line = "issue move #12,15 --project shop --to WIP --assign me";
        let moved = Command::Move(
            "shop".into(),
            github::Request {
                numbers: vec![12, 15],
                status: "WIP".into(),
                assign: Assign::Me,
            },
        );
        assert_eq!(parse(line).unwrap(), moved);
        let line = "pr list --project shop --search --web";
        assert_eq!(parse(line).unwrap(), look(Look::Prs("--web".into())));
        for wrong in [
            "issue delete 12 --project shop",
            "issue images 12",
            "issue diff 12 --project shop",
            "issue move --project shop --to WIP",
            "issue move 12 --project shop",
            "issue move 12 --project shop --to WIP --assign ana",
            "pr merge 12 --project shop",
            "pr read --web --project shop",
            "issue read 12",
            "worker",
            "worker new --name",
            "worker new --x y",
            "worker read",
            "worker deliver one {}",
            "gh --project shop pr merge 12",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }
}
