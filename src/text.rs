//! Tidies up text for display and for folder names.

use crate::language::{say, t};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const NAME_MAX: usize = 40;

/// Write `~` for the home folder, and cut the front if it is too long.
pub fn short_path(path: &Path, home: &Path, max: usize) -> String {
    let text = match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    };
    let len = text.chars().count();
    if len <= max {
        return text;
    }
    let tail: String = text.chars().skip(len + 1 - max).collect();
    format!("…{tail}")
}

/// Cut the end if it is too long.
pub fn clip(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let head: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{head}…")
}

/// Break text into lines, between two words if possible. Keeps the indent of the first line.
pub fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for mut rest in text.lines() {
        while let Some((end, _)) = rest.char_indices().nth(width) {
            // A space right behind the last column is a good place too.
            let next = rest[end..].chars().next().map_or(0, char::len_utf8);
            let indent = rest.len() - rest.trim_start().len();
            let space = rest[..end + next].rfind(' ').filter(|i| *i > indent);
            let cut = space.unwrap_or(end);
            lines.push(rest[..cut].trim_end().to_string());
            rest = rest[cut..].trim_start();
        }
        lines.push(rest.to_string());
    }
    lines
}

/// Turn free text into a safe folder name. Can be empty.
pub fn folder_name(text: &str) -> String {
    let safe = |c: char| {
        if c.is_alphanumeric() || "._-+".contains(c) {
            c
        } else {
            '-'
        }
    };
    let name: String = text.trim().chars().map(safe).take(NAME_MAX).collect();
    name.trim_matches(['.', '-']).to_string()
}

/// Leader name from its projects: the first two names, the rest are counted.
pub fn leader_name<'a>(projects: impl Iterator<Item = &'a Path>) -> String {
    let names: Vec<_> = projects
        .map(|p| p.file_name().unwrap_or_default().to_string_lossy())
        .collect();
    let mut parts: Vec<String> = names.iter().take(2).map(|n| n.to_string()).collect();
    if names.len() > 2 {
        parts.push(format!("+{}", names.len() - 2));
    }
    folder_name(&parts.join("-"))
}

/// Seconds since 1970.
pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_secs())
}

/// How long ago. Without "ago", so that it fits in the left column.
pub fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => t("just now").into(),
        60..3600 => say!("{}m ago", seconds / 60),
        3600..86_400 => say!("{}h ago", seconds / 3600),
        // Leaders from an older version did not record the time.
        s if s > 20 * 365 * 86_400 => String::new(),
        s => say!("{}d ago", s / 86_400),
    }
}

/// How long, as short as possible. Empty for less than a minute.
pub fn short_time(seconds: u64) -> String {
    match seconds {
        0..60 => String::new(),
        60..3600 => say!("{}m", seconds / 60),
        3600..86_400 => say!("{}h", seconds / 3600),
        _ => say!("{}d", seconds / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_between_words() {
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("  - ab cd\n\nx", 6), ["  - ab", "cd", "", "x"]);
        assert_eq!(wrap("ééééé é", 3), ["ééé", "éé", "é"]);
        assert_eq!(wrap("", 5), [""; 0]);
    }

    #[test]
    fn shortens_paths() {
        let home = Path::new("/h");
        assert_eq!(short_path(Path::new("/h/dev/x"), home, 20), "~/dev/x");
        assert_eq!(short_path(Path::new("/h"), home, 20), "~");
        assert_eq!(short_path(Path::new("/h/dev/long"), home, 5), "…long");
    }

    #[test]
    fn relative_time() {
        let texts = [5, 120, 7200, 200_000].map(ago);
        assert_eq!(texts, ["just now", "2m ago", "2h ago", "2d ago"]);
        assert_eq!(ago(now()), "");
    }

    #[test]
    fn folder_names_are_safe() {
        assert_eq!(folder_name("import CSV"), "import-CSV");
        assert_eq!(folder_name("../../etc"), "etc");
        assert_eq!(folder_name(" .. "), "");
        assert_eq!(folder_name("store.2.1"), "store.2.1");
    }

    #[test]
    fn leader_names_come_from_projects() {
        let name = |list: &[&str]| leader_name(list.iter().map(Path::new));
        assert_eq!(name(&["/x/store.2.1"]), "store.2.1");
        assert_eq!(
            name(&["/x/store.2.1", "/x/cashier-ai"]),
            "store.2.1-cashier-ai"
        );
        assert_eq!(name(&["/a", "/b", "/c", "/d"]), "a-b-+2");
        assert_eq!(name(&[]), "");
    }
}
