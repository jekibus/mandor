//! Pictures in an issue or PR and its comments, saved for the leader, which cannot reach GitHub.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use super::{WARNING, gh};

const MOST: usize = 20;
/// Bytes of one picture.
const SIZE: &str = "20000000";
/// The text as GitHub shows it, because only that holds addresses that work without a login.
const HTML: &str = "Accept: application/vnd.github.html+json";

/// `folder` must not be writable by the leader, otherwise it could lead somewhere else.
pub fn images(project: &Path, number: u64, folder: &Path) -> Result<String> {
    let path = format!("repos/{{owner}}/{{repo}}/issues/{number}");
    let read = |path: &str, filter: &str| {
        let args = ["api", "--method", "GET", "-H", HTML, path, "--jq", filter];
        gh(project, &args, "")
    };
    let mut html = read(&path, ".body_html // \"\"")?;
    html += &read(&format!("{path}/comments?per_page=100"), ".[].body_html")?;
    let all = addresses(&html);
    if all.is_empty() {
        return Ok(format!("#{number} has no pictures."));
    }
    fs::create_dir_all(folder)?;
    let mut text = format!("{WARNING}\n\nOpen them with the Read tool:\n");
    for (n, url) in all.iter().take(MOST).enumerate() {
        let n = n + 1;
        let saved = download(url).and_then(|data| {
            let kind = kind(&data).context("not a PNG, JPEG, GIF, or WebP picture")?;
            let file = folder.join(format!("{number}-{n}.{kind}"));
            fs::write(&file, data)?;
            Ok(file)
        });
        text += &match saved {
            Ok(file) => format!("- {}\n", file.display()),
            Err(e) => format!("- picture {n} could not be loaded: {e:#}\n"),
        };
    }
    if all.len() > MOST {
        text += &format!("{} more are not loaded.\n", all.len() - MOST);
    }
    Ok(text)
}

/// Addresses of pictures on GitHub's own servers, in their order.
fn addresses(html: &str) -> Vec<String> {
    let mut all = Vec::new();
    for tag in html.split("<img ").skip(1) {
        let tag = tag.split('>').next().unwrap_or_default();
        // With the space, so that `data-src` is not taken for it.
        let tag = format!(" {tag}");
        let Some((_, rest)) = tag.split_once(" src=\"") else {
            continue;
        };
        let url = rest
            .split('"')
            .next()
            .unwrap_or_default()
            .replace("&amp;", "&");
        let host = url
            .strip_prefix("https://")
            .and_then(|u| u.split('/').next());
        let ours = host.is_some_and(|h| h == "github.com" || h.ends_with(".githubusercontent.com"));
        let plain = url
            .chars()
            .all(|c| c.is_ascii_graphic() && !"\"\\".contains(c));
        if ours && plain && !all.contains(&url) {
            all.push(url);
        }
    }
    all
}

/// The address opens the picture for everybody who has it, so it goes through stdin.
fn download(url: &str) -> Result<Vec<u8>> {
    let mut curl = Command::new("curl");
    curl.args([
        "-q",
        "-sSfL",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--max-redirs",
        "3",
    ]);
    curl.args(["--max-time", "30", "--max-filesize", SIZE, "-K", "-"]);
    curl.current_dir("/").stdin(Stdio::piped());
    curl.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = curl.spawn().context("cannot run curl")?;
    let mut input = child.stdin.take().context("no input")?;
    input.write_all(format!("url = \"{url}\"\n").as_bytes())?;
    drop(input);
    let out = child.wait_with_output()?;
    if !out.status.success() {
        bail!("{}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(out.stdout)
}

fn kind(data: &[u8]) -> Option<&'static str> {
    match data {
        [0x89, b'P', b'N', b'G', ..] => Some("png"),
        [0xff, 0xd8, 0xff, ..] => Some("jpg"),
        [b'G', b'I', b'F', b'8', ..] => Some("gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("webp"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_pictures_from_github() {
        let html = r#"<p><img width="3" src="https://private-user-images.githubusercontent.com/1/a.png?jwt=x&amp;b=1" alt="a">
            <img src="https://private-user-images.githubusercontent.com/1/a.png?jwt=x&amp;b=1">
            <img src="http://github.com/a.png"><img src="https://example.invalid/a.png">
            <img data-src="https://github.com/b"><img src="https://github.com.example.invalid/a">
            <img src="https://github.com/user-attachments/assets/1"></p>"#;
        let first = "https://private-user-images.githubusercontent.com/1/a.png?jwt=x&b=1";
        let second = "https://github.com/user-attachments/assets/1";
        assert_eq!(addresses(html), [first, second]);
        assert_eq!(kind(b"\x89PNG\r\n"), Some("png"));
        assert_eq!(kind(b"<svg>"), None);
    }
}
