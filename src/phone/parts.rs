//! Long text in several messages, so that nothing is left out without saying so.

use super::LONG;

/// More messages than this are not read on a phone.
pub const MOST: usize = 5;

/// Split between lines if possible.
pub fn split(text: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut size = 0;
    for line in text.split_inclusive('\n') {
        let letters: Vec<char> = line.chars().collect();
        for piece in letters.chunks(LONG) {
            if size + piece.len() > LONG {
                parts.push(String::new());
                size = 0;
            }
            size += piece.len();
            if let Some(part) = parts.last_mut() {
                part.extend(piece);
            }
        }
    }
    parts
}

/// A plan can show code between two lines of "```". Only how long it is goes to the phone.
pub fn without_blocks(text: &str) -> String {
    let (mut out, mut hidden) = (Vec::new(), None);
    for line in text.lines() {
        let fence = line.trim_start().starts_with("```");
        match (fence, hidden) {
            (true, None) => hidden = Some(0),
            (true, Some(n)) => {
                out.push(format!("[code: {n}]"));
                hidden = None;
            }
            (false, Some(n)) => hidden = Some(n + 1),
            (false, None) => out.push(line.into()),
        }
    }
    out.extend(hidden.map(|n: usize| format!("[code: {n}]")));
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_every_letter() {
        let text = format!("{}\n{}", "short é line\n".repeat(600), "x".repeat(LONG * 2));
        let parts = split(&text);
        assert_eq!(parts.concat(), text);
        assert!(parts.iter().all(|p| p.chars().count() <= LONG));
        assert!(parts[0].ends_with('\n'), "between two lines");
        assert_eq!(split("one"), ["one"]);
    }

    #[test]
    fn hides_code() {
        let text = "1. Change\n```sql\nselect 1\nselect 2\n```\n2. Test\n```\nopen";
        assert_eq!(
            without_blocks(text),
            "1. Change\n[code: 2]\n2. Test\n[code: 1]"
        );
    }
}
