//! Commands of a project that a leader may run once the user approved them, such as its dev server.

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::check;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Run {
    pub name: String,
    pub command: String,
    /// Keeps running until it is stopped, such as a server.
    #[serde(default)]
    pub service: bool,
    /// The user approves every start by a leader.
    #[serde(default)]
    pub ask: bool,
    /// ID of the worker it is for. It is removed together with that worker.
    #[serde(default)]
    pub worker: Option<String>,
}

/// What a leader wants, by the name of the command.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    /// Its worker is still a name here.
    Set(Run),
    Off(String),
    List,
    Start(String),
    Stop(String),
    Restart(String),
    Log(String),
}

const USE: &str = "use: run set <name> --project <folder> --command <command> [--service] \
[--ask] [--worker <name>], run list --project <folder>, or run start|stop|restart|log|off <name> --project <folder>";

/// The words after `run`. Returns the project too.
pub fn parse(words: &[&str]) -> Result<(String, Wish)> {
    let (project, wish) = match *words {
        ["list", "--project", project] => (project, Wish::List),
        [
            "set",
            name,
            "--project",
            project,
            "--command",
            command,
            ref flags @ ..,
        ] => {
            let mut run = Run {
                name: valid(name)?,
                command: check::validate(command)?,
                ..Run::default()
            };
            let mut flags = flags.iter();
            while let Some(flag) = flags.next() {
                match *flag {
                    "--service" => run.service = true,
                    "--ask" => run.ask = true,
                    "--worker" => match flags.next() {
                        Some(name) => run.worker = Some(name.to_string()),
                        None => bail!(USE),
                    },
                    _ => bail!(USE),
                }
            }
            (project, Wish::Set(run))
        }
        [verb, name, "--project", project] => {
            let wish = match verb {
                "start" => Wish::Start,
                "stop" => Wish::Stop,
                "restart" => Wish::Restart,
                "log" => Wish::Log,
                "off" => Wish::Off,
                _ => bail!(USE),
            };
            (project, wish(name.into()))
        }
        _ => bail!(USE),
    };
    Ok((project.into(), wish))
}

/// Short, because it is also the title of a tab.
fn valid(name: &str) -> Result<String> {
    let letter = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    if name.is_empty() || name.len() > 24 || name.starts_with('-') || !name.chars().all(letter) {
        bail!("the name must be at most 24 letters, digits, or - _ . such as dev-server");
    }
    Ok(name.into())
}

/// How it is going, from its exit code and whether somebody stopped it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    /// Not started yet, or its tab is closed.
    Off,
    Running,
    Stopped,
    Ended(u32),
}

impl State {
    pub fn text(self) -> String {
        match self {
            Self::Off => "not running".into(),
            Self::Running => "running".into(),
            Self::Stopped => "stopped".into(),
            Self::Ended(0) => "finished".into(),
            Self::Ended(code) => format!("failed, exit code {code}"),
        }
    }

    pub fn mark(self) -> &'static str {
        match self {
            Self::Running => "●",
            Self::Ended(0) => "✓",
            Self::Ended(_) => "✕",
            Self::Off | Self::Stopped => "○",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_known_forms() {
        let parse = |text: &str| parse(&text.split(' ').collect::<Vec<_>>());
        let dev = Run {
            name: "dev".into(),
            command: "serve".into(),
            service: true,
            ..Run::default()
        };
        let set = "set dev --project shop --command serve --service";
        assert_eq!(parse(set).unwrap(), ("shop".into(), Wish::Set(dev)));
        let (_, wish) = parse("set t --project shop --command x --worker one --ask").unwrap();
        assert!(matches!(wish, Wish::Set(r) if r.ask && r.worker.as_deref() == Some("one")));
        let start = parse("start dev --project shop").unwrap();
        assert_eq!(start, ("shop".into(), Wish::Start("dev".into())));
        for wrong in [
            "",
            "start dev",
            "start dev --project shop --command x",
            "set dev --project shop",
            "set a/b --project shop --command x",
            "set --ask --project shop --command x",
            "set dev --project shop --command x --free",
            "set dev --project shop --command x --worker",
            "kill dev --project shop",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
        let lines = ["set", "dev", "--project", "shop", "--command", "a\nb"];
        assert!(super::parse(&lines).is_err(), "one line only");
    }
}
