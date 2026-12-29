//! Creates and opens `Mandor.app`, which sends Mandor's notifications. It only contains the script in
//! `notifier.applescript`. With its own app, clicking a notification opens the terminal.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use crate::notify::Note;

const SCRIPT: &str = include_str!("notifier.applescript");
const ID: &str = "local.mandor.notifier";

fn run(program: &str, args: &[&str]) -> Result<()> {
    let mut cmd = Command::new(program);
    let out = cmd.args(args).stdin(Stdio::null()).output()?;
    if !out.status.success() {
        bail!("{program}: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

/// Create the app if it does not exist yet, or if the script has changed.
fn build(base: &Path) -> Result<PathBuf> {
    let app = base.join("Mandor.app");
    let source = "Contents/Resources/notifier.applescript";
    if fs::read_to_string(app.join(source)).is_ok_and(|text| text == SCRIPT) {
        return Ok(app);
    }
    // Built elsewhere first, so that there is never a half-finished app.
    let temp = base.join(format!("run/{}.app", uuid::Uuid::new_v4().simple()));
    fs::create_dir_all(base.join("run"))?;
    let result = assemble(&temp, source).and_then(|()| {
        if app.exists() {
            fs::remove_dir_all(&app)?;
        }
        Ok(fs::rename(&temp, &app)?)
    });
    if result.is_err() {
        let _ = fs::remove_dir_all(&temp);
    }
    result.context("cannot create Mandor.app").map(|()| app)
}

fn assemble(app: &Path, source: &str) -> Result<()> {
    let path = app.to_str().context("invalid folder name")?;
    run("osacompile", &["-o", path, "-e", SCRIPT])?;
    fs::write(app.join(source), SCRIPT)?;
    let plist = app.join("Contents/Info.plist");
    let plist = plist.to_str().context("invalid folder name")?;
    let settings = [
        ("CFBundleIdentifier", "-string", ID),
        ("CFBundleName", "-string", "Mandor"),
        // Does not appear in the Dock.
        ("LSUIElement", "-bool", "true"),
    ];
    for (key, kind, value) in settings {
        run("plutil", &["-replace", key, kind, value, plist])?;
    }
    // Its content changed after it was made, so it is signed again for this laptop only.
    run("codesign", &["--force", "--sign", "-", path])
}

/// Send through `Mandor.app`. `terminal` is the ID of the app that opens on click.
pub fn send(base: &Path, terminal: &str, note: &Note) -> Result<()> {
    let app = build(base)?;
    let dir = base.join("run");
    fs::write(dir.join("terminal"), terminal)?;
    fs::write(dir.join("sender"), std::process::id().to_string())?;
    let _ = fs::remove_file(dir.join("clicked"));
    let line = |text: &str| text.replace(['\n', '\r'], " ");
    let text = format!("{}\n{}\n", line(&note.title), line(&note.body));
    let temp = dir.join("note.tmp");
    fs::write(&temp, text)?;
    fs::rename(&temp, dir.join("note"))?;
    run("open", &["-g", &app.to_string_lossy()])
}

/// A notification from this Mandor was just clicked. The mark is only read once.
pub fn clicked(base: &Path) -> bool {
    let dir = base.join("run");
    let own = std::process::id().to_string();
    let mine = || fs::read_to_string(dir.join("sender")).is_ok_and(|pid| pid == own);
    let mark = dir.join("clicked");
    mark.exists() && mine() && fs::remove_file(mark).is_ok()
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn builds_signed_app_once() {
        let base = crate::tests::temp_dir();
        let app = build(&base).unwrap();
        run("codesign", &["--verify", "--strict", app.to_str().unwrap()]).unwrap();
        let plist = fs::read(app.join("Contents/Info.plist")).unwrap();
        assert!(String::from_utf8_lossy(&plist).contains(ID));
        let time = || fs::metadata(&app).unwrap().created().unwrap();
        let first = time();
        build(&base).unwrap();
        assert_eq!(time(), first, "must not be created again");
        // A script from an older version is replaced.
        let source = app.join("Contents/Resources/notifier.applescript");
        fs::write(&source, "old").unwrap();
        build(&base).unwrap();
        assert_eq!(fs::read_to_string(&source).unwrap(), SCRIPT);
        assert_eq!(fs::read_dir(base.join("run")).unwrap().count(), 0);
    }

    #[test]
    #[ignore = "shows real notifications"]
    fn sends_real_note() {
        let base = PathBuf::from(std::env::var("HOME").unwrap()).join(".mandor");
        let note = Note {
            title: "Mandor · example".into(),
            body: "Click this to go back to the terminal.".into(),
            place: None,
        };
        let terminal = std::env::var("__CFBundleIdentifier").unwrap();
        send(&base, &terminal, &note).unwrap();
    }
}
