use std::fs;
use std::path::Path;

use anyhow::{Context, anyhow};

use super::*;

fn known(text: &str) -> bool {
    indonesian().contains_key(text)
}

#[test]
fn translations_fit() {
    let all = indonesian::ALL.iter().copied().flatten();
    let mut seen = HashMap::new();
    for (english, other) in all.chain(indonesian::ERRORS.into_iter().flatten()) {
        let places = |text: &str| text.matches("{}").count();
        assert_eq!(places(english), places(other), "{english}");
        let ends = |text: &str| {
            let chars = [text.chars().next(), text.chars().last()];
            chars.map(|c| c.filter(|c| c.is_whitespace()))
        };
        assert_eq!(ends(english), ends(other), "{english:?}");
        // The width of a button is its length in bytes.
        assert!(!other.contains('[') || !other.starts_with('[') || other.is_ascii());
        // The same key does the same thing in every language.
        if let Some((key, _)) = english.split_once(' ')
            && let "[Y" | "[R" | "[ESC" | "[ENTER" | "[A" | "[^S" | "[D" | "[M" | "[S" | "[O" = key
        {
            assert!(other.starts_with(&format!("{key} ")), "{english}");
        }
        assert_eq!(seen.insert(*english, ()), None, "twice: {english}");
    }
}

#[test]
fn fills_in_values() {
    let text = "Question {} of {}";
    assert_eq!(Language::Auto.fill(text, &["1", "{}"]), "Question 1 of {}");
    assert_eq!(
        Language::Indonesian.fill(text, &["1", "2"]),
        "Pertanyaan 1 dari 2"
    );
    assert_eq!(Language::Indonesian.say("unknown"), "unknown");
    assert!(Language::Auto.guide().is_empty());
}

#[test]
fn errors_are_recognized_with_their_values() {
    assert_eq!(values("a {} b {}", "a 1 b 2"), Some(vec!["1", "2"]));
    assert_eq!(values("{} is gone", "x is gone"), Some(vec!["x"]));
    assert_eq!(values("same", "same"), Some(vec![]));
    assert_eq!(values("same", "same but longer"), None);
    assert_eq!(values("a {} b", "a b"), None);
    let missing = || Err::<(), _>(anyhow!("fatal: no such ref")).context("cannot run git");
    assert_eq!(
        error(&missing().unwrap_err()),
        "cannot run git: fatal: no such ref"
    );
    set(Language::Indonesian);
    let text = error(&missing().unwrap_err());
    assert_eq!(text, "git tidak bisa dijalankan: fatal: no such ref");
}

/// A literal in the source as the text it stands for. `text` starts after its first quote.
fn literal(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('\n') => while chars.next_if(|c| c.is_whitespace()).is_some() {},
                other => out.extend(other),
            },
            c => out.push(c),
        }
    }
    out
}

/// The source files without their tests.
fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let (path, name) = (entry.path(), entry.file_name());
        let name = name.to_string_lossy();
        if name.contains("tests") || name.starts_with("language") {
            continue;
        }
        if path.is_dir() {
            sources(&path, out);
        } else if name.ends_with(".rs") {
            let text = fs::read_to_string(&path).unwrap();
            let code = text.split("#[cfg(test)]\nmod ").next().unwrap();
            out.push((path.to_string_lossy().into(), code.into()));
        }
    }
}

/// Texts after one of `marks`, which end right before the text or its constant.
fn texts(code: &str, marks: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for mark in marks {
        for (at, _) in code.match_indices(mark) {
            let own = code[..at].chars().next_back();
            if own.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let rest = code[at + mark.len()..].trim_start();
            if let Some(text) = rest.strip_prefix('"') {
                out.push(literal(text));
                continue;
            }
            let name = rest
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .next();
            let name = name.filter(|n| n.chars().next().is_some_and(char::is_uppercase));
            let found = name.and_then(|n| code.split_once(&format!("const {n}: &str = ")));
            if let Some((_, text)) = found {
                out.push(literal(text.trim_start().strip_prefix('"').unwrap()));
            }
        }
    }
    out
}

/// The names in `{name}` are left out, as in the keys of the tables.
fn nameless(code: &str) -> String {
    let mut out = String::new();
    let mut parts = code.split('{');
    out += parts.next().unwrap();
    for part in parts {
        out.push('{');
        out += match part.split_once('}') {
            Some((name, _)) if name.len() < 40 && !name.contains('\n') => &part[name.len()..],
            _ => part,
        };
    }
    out
}

/// An error that got another text must get another translation too.
#[test]
fn translated_errors_exist() {
    let mut all = Vec::new();
    sources(Path::new("src"), &mut all);
    let all: Vec<String> = all.iter().map(|(_, code)| nameless(code)).collect();
    let all: Vec<String> = all
        .iter()
        .flat_map(|code| {
            code.match_indices('"')
                .map(|(at, _)| literal(&code[at + 1..]))
        })
        .collect();
    for (key, _) in indonesian::ERRORS.into_iter().flatten() {
        let made = ["On the branch: {}. ", "Pushed. "];
        let key = made
            .iter()
            .fold(*key, |key, done| key.trim_start_matches(done));
        let found = all
            .iter()
            .any(|t| t == key || t.strip_prefix("{}") == Some(key));
        assert!(found, "{key}");
    }
}

#[test]
fn leaders_know_the_buttons_of_the_screen() {
    let guide = "delete it with [DEL] under RUN in [DETAILS], not [--draft]";
    assert_eq!(Language::Auto.buttons(guide), guide);
    assert_eq!(
        Language::Indonesian.buttons(guide),
        "delete it with [HAPUS] under PERINTAH in [DETAIL], not [--draft]"
    );
}

/// A new text on the screen needs a translation, or the screen mixes two languages.
#[test]
fn nothing_is_missing() {
    let mut all = Vec::new();
    sources(Path::new("src"), &mut all);
    let mut missing = Vec::new();
    for (file, code) in &all {
        for text in texts(code, &["t(", "en(", "say!(", "say(", "fill("]) {
            if !known(&text) {
                missing.push(format!("{file}: {text:?}"));
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}
