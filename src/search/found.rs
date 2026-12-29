//! Results of searching files and their contents.

use super::{Entry, Target};
use crate::files::Hit;

/// The most files shown. Beyond that a more precise text is needed.
const FILES: usize = 100;
/// Text before the match, if the line is too long.
const BEFORE: usize = 10;

pub fn words(query: &str) -> Vec<String> {
    let query = query.to_lowercase();
    query.split_whitespace().map(String::from).collect()
}

pub fn has_all(text: &str, words: &[String]) -> bool {
    words.iter().all(|w| text.contains(w))
}

/// Matching files. A match in the name comes before a match in only the folder.
pub fn files(paths: &[String], query: &str) -> Vec<Entry> {
    let words = words(query);
    let mut found: Vec<_> = paths
        .iter()
        .filter_map(|path| {
            let lower = path.to_lowercase();
            if !has_all(&lower, &words) {
                return None;
            }
            let name = lower.rsplit('/').next().unwrap_or(&lower);
            let starts = words.first().is_some_and(|w| name.starts_with(w));
            let rank = match (starts, has_all(name, &words)) {
                (true, true) => 0,
                (_, true) => 1,
                _ => 2,
            };
            let size = if words.is_empty() { 0 } else { path.len() };
            Some((rank, size, path))
        })
        .collect();
    found.sort();
    let found = found.into_iter().take(FILES);
    found
        .map(|(_, _, path)| Entry {
            text: path.clone(),
            target: Target::File(path.clone()),
        })
        .collect()
}

pub fn text(hit: &Hit, query: &str) -> Entry {
    Entry {
        text: around(&hit.text, query),
        target: Target::Text(hit.clone()),
    }
}

/// The match must be visible, so the start of a long line is skipped.
fn around(text: &str, query: &str) -> String {
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let all: Vec<char> = text.chars().map(lower).collect();
    let query: Vec<char> = query.chars().map(lower).collect();
    let at = all.windows(query.len().max(1)).position(|w| w == query);
    match at.unwrap_or(0).saturating_sub(BEFORE) {
        0 => text.into(),
        skip => format!("…{}", text.chars().skip(skip).collect::<String>()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn best_file_names_come_first() {
        let paths = [
            "basket/other.js",
            "src/text-basket.js",
            "src/basket.js",
            "src/server.js",
            "test/Basket.test.js",
        ];
        let paths = paths.map(String::from);
        let seen = |query: &str| -> Vec<String> {
            files(&paths, query).into_iter().map(|e| e.text).collect()
        };
        let want = [
            "src/basket.js",
            "test/Basket.test.js",
            "src/text-basket.js",
            "basket/other.js",
        ];
        assert_eq!(seen("BASK"), want);
        assert_eq!(seen("test bask"), ["test/Basket.test.js"]);
        assert_eq!(seen("").len(), 5);
        assert!(seen("not-present").is_empty());
        let many: Vec<_> = (0..500).map(|n| format!("{n}.txt")).collect();
        assert_eq!(files(&many, "txt").len(), FILES);
    }

    #[test]
    fn long_lines_start_near_the_match() {
        assert_eq!(around("let Discount = 1", "discount"), "let Discount = 1");
        let text = format!("{}price - Discount", "x".repeat(50));
        assert_eq!(around(&text, "discount"), "…xxprice - Discount");
    }
}
