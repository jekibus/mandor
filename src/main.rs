//! Mandor: manages many Claude Code sessions from one screen.

mod account;
mod app;
mod awake;
mod background;
mod bar;
mod bases;
mod check;
mod claude;
mod cleanup;
mod columns;
mod command;
mod delivery;
#[cfg(test)]
mod delivery_tests;
mod desk;
mod details;
mod drafts;
mod editor;
mod files;
mod folder;
mod form;
mod forward;
mod github;
#[cfg(test)]
mod github_tests;
mod gitops;
mod inbox;
mod input;
mod ipc;
mod language;
#[cfg(test)]
mod leader_tests;
mod limits;
mod manager;
mod notifier;
mod notify;
mod panel;
mod phone;
mod process;
mod pull;
mod question;
mod remote;
mod run;
mod screen;
mod search;
mod secrets;
mod session;
mod single;
mod statusline;
mod store;
mod tabs;
mod terminal;
#[cfg(test)]
mod tests;
mod text;
mod trust;
#[cfg(test)]
mod ui_tests;
mod vault;
mod view;
mod worker;
#[cfg(test)]
mod worker_tests;

use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::remote::bridge::{self, BRIDGE};
use crate::remote::news::NEWS;
use crate::remote::picture::{self, PICTURE};

const USAGE: &str = "\
Usage: mandor [account | sh:command]...

  mandor             open Mandor, or come back to it if it still runs
  mandor me work     open sessions for ~/.claude-me and ~/.claude-work
  mandor job sh:zsh  one Claude session and one shell
  mandor remote      Mandor on another computer. The first time: mandor remote <user>@<computer>
  mandor remote share <host:port>...   let it open these sites through this computer, or: off

On Linux, for a shared computer:
  mandor vault       an encrypted home for logins and projects
  mandor lock        stop everything and lock the vault";

fn main() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        // Old leaders keep using the guide from when their conversation was created.
        match std::env::var_os(ipc::LEADER) {
            Some(_) => println!("{}", command::latest_guide()?),
            None => println!("{USAGE}"),
        }
        return Ok(());
    }
    if args.first().is_some_and(|a| a == "--version") {
        println!("mandor {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    match args.first().map(String::as_str) {
        Some("worker" | "issue" | "pr" | "check" | "run" | "gh" | "fetch") => {
            return command::worker(args);
        }
        Some("statusline") => {
            statusline::run();
            return Ok(());
        }
        Some("hook") => {
            command::hook();
            return Ok(());
        }
        Some("vault") => return vault::setup(&args[1..]),
        Some(vault::LOCK) => return vault::close(true),
        Some(NEWS) => return remote::news::relay(&vault::base()?),
        Some(BRIDGE) => return bridge::listen(),
        Some(PICTURE) => return picture::give(),
        Some(vault::LOCK_UNUSED) => return vault::close(false),
        _ => {}
    }
    if args.first().is_some_and(|a| a == "remote") {
        let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
        let base = std::env::var_os("MANDOR_HOME").map_or(home.join(".mandor"), PathBuf::from);
        if args.get(1).is_some_and(|a| a == "share") {
            return remote::share(&base, &args[2..]);
        }
        std::process::exit(remote::open(&base, args.get(1).map(String::as_str))?);
    }
    let background = [background::HOST, background::SCREEN];
    let new = !args
        .first()
        .is_some_and(|a| background.contains(&a.as_str()));
    // May change `HOME`.
    let guard = if new { vault::enter()? } else { None };
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    let base = std::env::var_os("MANDOR_HOME").map_or(home.join(".mandor"), PathBuf::from);
    match args.first().map(String::as_str) {
        Some(background::HOST) => background::host(&base, &args[1..]),
        Some(background::SCREEN) => {
            args.remove(0);
            screen::run(&home, &base, &args)
        }
        _ => match background::open(&base, &args, guard) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("mandor: {e:#}");
                std::process::exit(1);
            }
        },
    }
}
