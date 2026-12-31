//! `mandor vault …`: installs the helper as root once, then creates the vault.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

use super::{HELPER, Vault, account, helper, prepare};

const SCRIPT: &str = include_str!("helper.sh");
const NEEDED: [&str; 4] = ["cryptsetup", "mkfs.ext4", "fsck.ext4", "visudo"];

pub fn run(args: &[String]) -> Result<()> {
    if !cfg!(target_os = "linux") {
        bail!("the vault only works on Linux");
    }
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        [] => status(),
        ["install", user] => install(user),
        ["create"] => create(),
        _ => bail!("use one of: mandor vault, mandor vault install <user>, mandor vault create"),
    }
}

fn status() -> Result<()> {
    match Vault::find() {
        Some(v) if v.mounted() => println!("The vault is open: {}", v.dir.display()),
        Some(_) => println!("The vault is locked. Type mandor to open it."),
        None if Path::new(HELPER).exists() => {
            println!("There is no vault yet. Create it with: mandor vault create")
        }
        None => {
            let (user, _) = account().context("unknown user")?;
            let program = crate::process::program()?;
            println!(
                "There is no vault yet. First, once, as root:\n  sudo {} vault install {user}\n\
                 Then: mandor vault create",
                program.display()
            );
        }
    }
    Ok(())
}

/// Lets `user` run the helper, and nothing else, as root.
fn install(user: &str) -> Result<()> {
    if unsafe { libc::geteuid() } != 0 {
        bail!("run this as root");
    }
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-".contains(c);
    if user.is_empty() || user == "root" || !user.chars().all(plain) {
        bail!("this user name does not work for a vault: {user}");
    }
    let missing: Vec<&str> = NEEDED
        .into_iter()
        .filter(|name| {
            !["/usr/sbin", "/usr/bin", "/sbin"]
                .iter()
                .any(|d| Path::new(d).join(name).exists())
        })
        .collect();
    if !missing.is_empty() {
        bail!(
            "missing: {}. On Ubuntu: apt install cryptsetup-bin e2fsprogs sudo",
            missing.join(", ")
        );
    }
    write(HELPER, SCRIPT, 0o755)?;
    let actions = ["create", "open", "close"].map(|action| format!("{HELPER} {action}"));
    let rule = format!("{user} ALL=(root) NOPASSWD: {}\n", actions.join(", "));
    // A broken file here would stop sudo for everyone, so it is checked first.
    let new = "/etc/mandor-vault.sudoers";
    write(new, &rule, 0o440)?;
    let check = Command::new("visudo").args(["-cqf", new]).status()?;
    if !check.success() {
        let _ = fs::remove_file(new);
        bail!("sudo does not accept the rule for {user}");
    }
    fs::rename(new, format!("/etc/sudoers.d/mandor-vault-{user}"))?;
    println!("Ready. Now {user} can run: mandor vault create");
    Ok(())
}

fn write(path: &str, text: &str, mode: u32) -> Result<()> {
    fs::write(path, text).with_context(|| format!("cannot write {path}"))?;
    Ok(fs::set_permissions(path, fs::Permissions::from_mode(mode))?)
}

fn create() -> Result<()> {
    if Vault::find().is_some() {
        bail!("there is already a vault, type mandor to open it");
    }
    if !Path::new(HELPER).exists() {
        return status();
    }
    println!(
        "Choose a password for the vault. Nobody can open it without this password, so keep it \
         somewhere safe."
    );
    helper("create")?;
    let vault = Vault::find().context("the vault was not created")?;
    prepare(&vault, true)?;
    println!(
        "The vault is open: {}\nType mandor. Logins and projects from before stay where they are, \
         outside the vault.",
        vault.dir.display()
    );
    Ok(())
}
