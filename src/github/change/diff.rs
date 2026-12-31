//! The lines that differ between two texts, for the Inbox.

/// Unchanged lines shown around a change.
const AROUND: usize = 2;

/// Lines start with "-", "+", or a space. Longer unchanged parts are left out.
pub fn diff(old: &str, new: &str) -> String {
    let (a, b): (Vec<_>, Vec<_>) = (old.lines().collect(), new.lines().collect());
    // `same[i][j]`: how many lines the rests from `i` and `j` have in common.
    let mut same = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            same[i][j] = match a[i] == b[j] {
                true => same[i + 1][j + 1] + 1,
                false => same[i + 1][j].max(same[i][j + 1]),
            };
        }
    }
    let (mut i, mut j, mut all) = (0, 0, Vec::new());
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            all.push((' ', a[i]));
            (i, j) = (i + 1, j + 1);
        } else if j == b.len() || (i < a.len() && same[i + 1][j] >= same[i][j + 1]) {
            all.push(('-', a[i]));
            i += 1;
        } else {
            all.push(('+', b[j]));
            j += 1;
        }
    }
    let near = |n: usize| {
        let part = &all[n.saturating_sub(AROUND)..(n + AROUND + 1).min(all.len())];
        part.iter().any(|(sign, _)| *sign != ' ')
    };
    let (mut text, mut skipped) = (String::new(), false);
    for (n, (sign, line)) in all.iter().enumerate() {
        if near(n) {
            text += &format!("{sign} {line}\n");
        } else if !skipped {
            text += "  ⋯\n";
        }
        skipped = !near(n);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_changes_and_a_little_around_them() {
        let old = "a\nb\nc\nd\n- [x] one\n- [ ] two\ne";
        let new = "a\nb\nc\nd\n- [x] one\n- [ ] 2\n- [ ] 3\ne";
        assert_eq!(
            diff(old, new),
            "  ⋯\n  d\n  - [x] one\n- - [ ] two\n+ - [ ] 2\n+ - [ ] 3\n  e\n"
        );
        assert_eq!(diff("", "x"), "+ x\n");
        assert_eq!(diff("x\ny", ""), "- x\n- y\n");
    }
}
