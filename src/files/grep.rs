//! Searches text in all files, except those ignored by git.

use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::Stdio;

use anyhow::{Context, Result};

use crate::worker::git_command;

/// The most results shown, and the most from one file.
const HITS: usize = 100;
const PER_FILE: &str = "--max-count=20";
/// A line this long is usually minified code. The rest of it is not read.
const LONG: u64 = 4000;

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: String,
    pub line: usize,
    pub text: String,
}

/// Upper and lower case are treated the same, and `query` is matched exactly as typed.
pub fn grep(dir: &Path, query: &str) -> Result<Vec<Hit>> {
    let mut command = git_command(dir);
    command.env("GIT_OPTIONAL_LOCKS", "0").args([
        "grep",
        "-nIFiz",
        "--no-color",
        "--untracked",
        PER_FILE,
        "-e",
        query,
    ]);
    command.stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = command.spawn().context("cannot run git")?;
    let mut output = BufReader::new(child.stdout.take().context("git has no output")?);
    let mut hits = Vec::new();
    while hits.len() < HITS {
        let mut line = Vec::new();
        if output.by_ref().take(LONG).read_until(b'\n', &mut line)? == 0 {
            break;
        }
        if line.last() != Some(&b'\n') {
            output.skip_until(b'\n')?;
        }
        hits.extend(parse(&String::from_utf8_lossy(&line)));
    }
    // That is enough, so the rest does not need to be searched.
    let _ = child.kill();
    let _ = child.wait();
    Ok(hits)
}

fn parse(line: &str) -> Option<Hit> {
    let mut parts = line.splitn(3, '\0');
    let (path, number, text) = (parts.next()?, parts.next()?, parts.next()?);
    let text = text.trim().replace('\t', " ");
    Some(Hit {
        path: path.into(),
        line: number.parse().ok()?,
        text: text.chars().filter(|c| !c.is_control()).collect(),
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::worker::git;

    #[test]
    fn finds_text_but_skips_ignored_files() {
        let dir = crate::tests::temp_dir();
        git(&dir, &["init", "-q"]).unwrap();
        fs::write(dir.join(".gitignore"), ".env\nnode_modules\n").unwrap();
        fs::create_dir_all(dir.join("node_modules")).unwrap();
        for name in [".env", "node_modules/x.js"] {
            fs::write(dir.join(name), "Discount secret").unwrap();
        }
        fs::write(dir.join("image"), b"discount\0\x01").unwrap();
        fs::write(dir.join("a b.js"), "one\n\tprice - DISCOUNT (x)\n").unwrap();
        let hits = grep(&dir, "- discount (").unwrap();
        let want = Hit {
            path: "a b.js".into(),
            line: 2,
            text: "price - DISCOUNT (x)".into(),
        };
        assert_eq!(hits, [want]);
        assert_eq!(grep(&dir, "discount").unwrap().len(), 1);
        assert!(grep(&dir, "--not-present").unwrap().is_empty());

        // A very long line does not swallow the lines after it.
        let long = format!("discount{}\ndiscount last\n", "x".repeat(20_000));
        fs::write(dir.join("a b.js"), long).unwrap();
        let hits = grep(&dir, "discount").unwrap();
        assert_eq!((hits.len(), hits[1].text.as_str()), (2, "discount last"));
        for n in 0..10 {
            fs::write(dir.join(format!("{n}")), "discount\n".repeat(50)).unwrap();
        }
        assert_eq!(grep(&dir, "discount").unwrap().len(), HITS);
    }
}
