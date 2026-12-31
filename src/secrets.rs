//! Files with logins. Leaders, workers, and project checks may not read them.

use std::path::{Path, PathBuf};

const NAMES: [&str; 6] = [
    ".config/gh",
    ".ssh",
    ".gnupg",
    ".netrc",
    ".git-credentials",
    ".config/git/credentials",
];

/// On macOS most logins are in the Keychain. On Linux they are plain files.
pub fn paths(home: &Path, base: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = NAMES.iter().map(|name| home.join(name)).collect();
    let accounts = crate::claude::accounts(home);
    let folders = accounts.iter().map(|a| crate::claude::config_dir(home, a));
    let folders = folders.chain([home.join(".claude")]);
    all.extend(folders.map(|dir| dir.join(".credentials.json")));
    all.push(crate::phone::folder(base));
    // The socket of the screen can press keys in the Inbox. On macOS the leader needs its own
    // socket in this folder, and the sandbox keeps the others closed.
    if cfg!(target_os = "linux") {
        all.push(base.join("run"));
    }
    all
}

#[cfg(test)]
mod tests {
    #[test]
    fn covers_every_account() {
        let home = crate::tests::temp_dir();
        std::fs::create_dir(home.join(".claude-one")).unwrap();
        let all = super::paths(&home, &home.join("data"));
        for name in [".config/gh", ".claude-one/.credentials.json", "data/phone"] {
            assert!(all.contains(&home.join(name)), "{name}");
        }
    }
}
