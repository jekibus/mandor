//! Turns file contents and diffs into coloured lines.

use std::path::Path;
use std::sync::LazyLock;

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Span;
use syntect::easy::HighlightLines;
use syntect::highlighting::{Color as Ink, FontStyle, Theme};
use syntect::parsing::SyntaxSet;
use two_face::theme::EmbeddedThemeName;

use crate::editor::Paint;

/// After this many lines the rest is shown without colour, to stay fast.
const COLORED: usize = 5000;
/// A line this long is usually minified code.
const LONG: usize = 1000;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);
/// Uses the user's terminal colours, so it is readable in dark and light themes.
static THEME: LazyLock<Theme> =
    LazyLock::new(|| two_face::theme::extra()[EmbeddedThemeName::Ansi].clone());

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tone {
    #[default]
    Same,
    Added,
    Removed,
    /// Boundary between parts of a diff.
    Gap,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub number: Option<usize>,
    pub tone: Tone,
    pub text: Vec<Span<'static>>,
}

/// Control characters can break the screen.
fn clean(text: &str) -> String {
    let text = text.replace('\t', "    ");
    text.chars().filter(|c| !c.is_control()).collect()
}

/// This theme puts the terminal colour number in `r`, with `a` as the marker.
fn color(ink: Ink) -> Color {
    match ink.a {
        // Blue is almost unreadable on black in many terminal themes.
        0 if matches!(ink.r, 4 | 12) => Color::LightCyan,
        0 => Color::Indexed(ink.r),
        1 => Color::Reset,
        _ => Color::Rgb(ink.r, ink.g, ink.b),
    }
}

/// Colours of each line: the styles and their length in bytes.
pub fn full(path: &str, text: &str) -> Vec<Paint> {
    let name = Path::new(path).file_name().unwrap_or_default();
    let name = name.to_string_lossy();
    let ending = name.rsplit('.').next().unwrap_or_default();
    let known = SYNTAXES.find_syntax_by_extension(&name);
    let known = known.or_else(|| SYNTAXES.find_syntax_by_extension(ending));
    let first = || SYNTAXES.find_syntax_by_first_line(text.lines().next()?);
    let packed = text.lines().any(|l| l.len() > LONG);
    let Some(syntax) = known.or_else(first).filter(|_| !packed) else {
        return Vec::new();
    };
    let mut painter = HighlightLines::new(syntax, &THEME);
    let row = |line: &str| {
        let ended = format!("{line}\n");
        let parts = painter.highlight_line(&ended, &SYNTAXES);
        let parts = parts.unwrap_or_default().into_iter();
        parts
            .map(|(style, part)| {
                let look = Style::new().fg(color(style.foreground));
                match style.font_style.contains(FontStyle::BOLD) {
                    true => (look.add_modifier(Modifier::BOLD), part.len()),
                    false => (look, part.len()),
                }
            })
            .collect()
    };
    text.split('\n').take(COLORED).map(row).collect()
}

pub fn diff(text: &str) -> Vec<Row> {
    let mut rows = Vec::new();
    let (mut old, mut new) = (0, 0);
    // Before the first "@@" there are only file names.
    let from = text.find("\n@@ ").map_or(0, |i| i + 1);
    for line in text[from..].lines() {
        let (tone, number) = match line.as_bytes().first() {
            Some(b'@') => {
                (old, new) = hunk(line).unwrap_or((old, new));
                (Tone::Gap, None)
            }
            Some(b'+') => {
                new += 1;
                (Tone::Added, Some(new - 1))
            }
            Some(b'-') => {
                old += 1;
                (Tone::Removed, Some(old - 1))
            }
            Some(b' ') => {
                (old, new) = (old + 1, new + 1);
                (Tone::Same, Some(new - 1))
            }
            // For example "Binary files differ" and "\ No newline at end of file".
            _ => (Tone::Gap, None),
        };
        let style = match tone {
            Tone::Same => Style::new(),
            Tone::Added => Style::new().fg(Color::Green),
            Tone::Removed => Style::new().fg(Color::Red),
            Tone::Gap => Style::new().fg(Color::Cyan),
        };
        rows.push(Row {
            number,
            tone,
            text: vec![Span::styled(clean(line), style)],
        });
    }
    rows
}

/// The commit message, then the diff of each file below its name.
pub fn commit(text: &str) -> Vec<Row> {
    let plain = |line: &str, style: Style| Row {
        text: vec![Span::styled(clean(line), style)],
        ..Row::default()
    };
    let start = match text.starts_with("diff --git ") {
        true => 0,
        false => text.find("\ndiff --git ").map_or(text.len(), |i| i + 1),
    };
    let (message, changes) = text.split_at(start);
    let mut rows: Vec<_> = message
        .trim_end()
        .lines()
        .map(|l| plain(l, Style::new()))
        .collect();
    for part in changes.split("\ndiff --git ") {
        let part = part.strip_prefix("diff --git ").unwrap_or(part);
        let Some(names) = part.lines().next() else {
            continue;
        };
        // "a/name b/name": without a rename, both are always the same.
        let half = names.get(names.len() / 2 + 1..).unwrap_or(names);
        let name = half.strip_prefix("b/").unwrap_or(names);
        rows.push(Row::default());
        rows.push(plain(name, Style::new().add_modifier(Modifier::BOLD)));
        match part.contains("\n@@ ") {
            true => rows.extend(diff(part)),
            // A binary file, an empty file, or only its permissions changed.
            false => {
                let rest = part.lines().skip(1).filter(|l| !l.starts_with("index "));
                rows.extend(rest.map(|l| plain(l, Style::new().fg(Color::Cyan))));
            }
        }
    }
    rows
}

/// The first line from "@@ -12,3 +14,5 @@".
fn hunk(line: &str) -> Option<(usize, usize)> {
    let mut parts = line.split(' ').skip(1);
    let mut start = |sign| {
        let part = parts.next()?.strip_prefix(sign)?;
        part.split(',').next()?.parse().ok()
    };
    Some((start('-')?, start('+')?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_diff_lines() {
        let text =
            "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -2,2 +2,3 @@ fn\n a\n-b\n+c\n+\td\u{1b}[2J\n";
        let rows = diff(text);
        let seen: Vec<_> = rows.iter().map(|r| (r.number, r.tone)).collect();
        let want = [
            (None, Tone::Gap),
            (Some(2), Tone::Same),
            (Some(3), Tone::Removed),
            (Some(3), Tone::Added),
            (Some(4), Tone::Added),
        ];
        assert_eq!(seen, want);
        assert_eq!(rows[4].text[0].content, "+    d[2J");
    }

    #[test]
    fn commit_lists_every_file() {
        let text = "abc\nTest\n\nmessage\n\ndiff --git a/a b.txt b/a b.txt\nindex 1..2\n--- a/a b.txt\n+++ b/a b.txt\n@@ -1 +1 @@\n-x\n+y\ndiff --git a/g.png b/g.png\nindex 1..2\nBinary files differ\n";
        let rows = commit(text);
        let line = |r: &Row| {
            r.text
                .iter()
                .map(|s| s.content.to_string())
                .collect::<String>()
        };
        let lines: Vec<_> = rows.iter().map(line).collect();
        let want = [
            "abc",
            "Test",
            "",
            "message",
            "",
            "a b.txt",
            "@@ -1 +1 @@",
            "-x",
            "+y",
            "",
            "g.png",
            "Binary files differ",
        ];
        assert_eq!(lines, want);
        assert_eq!(commit("abc\n\nmessage\n").len(), 3);
    }

    #[test]
    fn blue_becomes_cyan() {
        let ink = |r| Ink {
            r,
            g: 0,
            b: 0,
            a: 0,
        };
        assert_eq!(color(ink(4)), Color::LightCyan);
        assert_eq!(color(ink(2)), Color::Indexed(2));
    }

    #[test]
    fn colors_common_languages() {
        for (path, text) in [
            ("a.ts", "const x: string = \"text\";"),
            ("a.svelte", "<script>let x = 1;</script>"),
            ("a.rs", "fn main() {}"),
            ("a.toml", "[package]\nname = \"x\""),
            ("Dockerfile", "FROM alpine"),
            ("without-extension", "#!/bin/bash\necho hello"),
        ] {
            let rows = full(path, text);
            let colors = rows.iter().flatten().map(|(style, _)| style.fg);
            let plain = [None, Some(Color::Reset)];
            assert!(colors.into_iter().any(|c| !plain.contains(&c)), "{path}");
        }
        let packed = "x".repeat(LONG + 1);
        assert!(full("a.js", &packed).is_empty());
    }
}
