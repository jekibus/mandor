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
}

/// What a leader wants, by the name of the command.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    Set(Run),
    Off(String),
    List,
    Start(String),
    Stop(String),
    Restart(String),
    Log(String),
}

const USE: &str = "use: run set <name> --project <folder> --command <command> [--service] \
[--ask], run list --project <folder>, or run start|stop|restart|log|off <name> --project <folder>";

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
            if flags.iter().any(|f| !["--service", "--ask"].contains(f)) {
                bail!(USE);
            }
            let run = Run {
                name: valid(name)?,
                command: check::validate(command)?,
                service: flags.contains(&"--service"),
                ask: flags.contains(&"--ask"),
            };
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
            ask: false,
        };
        let set = "set dev --project shop --command serve --service";
        assert_eq!(parse(set).unwrap(), ("shop".into(), Wish::Set(dev)));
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
            "kill dev --project shop",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
        let lines = ["set", "dev", "--project", "shop", "--command", "a\nb"];
        assert!(super::parse(&lines).is_err(), "one line only");
    }
}
