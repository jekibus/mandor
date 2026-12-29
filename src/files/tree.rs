//! Folders and files that can be opened and closed.

use std::collections::{BTreeMap, BTreeSet};

/// Content of each folder: its folders first, then its files.
#[derive(Default)]
pub struct Tree {
    folders: BTreeMap<String, (BTreeSet<String>, Vec<String>)>,
    open: BTreeSet<String>,
    /// All files, for searching.
    pub paths: Vec<String>,
}

impl Tree {
    /// `paths` must be sorted. Open folders stay open.
    pub fn fill(&mut self, paths: Vec<String>) {
        self.folders.clear();
        self.paths.clone_from(&paths);
        for path in paths {
            let mut parent = String::new();
            let ends: Vec<_> = path.match_indices('/').map(|(i, _)| i).collect();
            for end in ends {
                let folder = &path[..end];
                let entry = self.folders.entry(parent).or_default();
                entry.0.insert(folder.into());
                parent = folder.into();
            }
            self.folders.entry(parent).or_default().1.push(path);
        }
    }

    pub fn toggle(&mut self, folder: String) {
        if !self.open.remove(&folder) {
            self.open.insert(folder);
        }
    }

    /// Visible lines: depth, path, and whether the folder is open.
    pub fn rows(&self) -> Vec<(usize, &str, Option<bool>)> {
        let mut rows = Vec::new();
        self.walk("", 0, &mut rows);
        rows
    }

    fn walk<'a>(&'a self, at: &str, deep: usize, rows: &mut Vec<(usize, &'a str, Option<bool>)>) {
        let Some((folders, files)) = self.folders.get(at) else {
            return;
        };
        for folder in folders {
            let open = self.open.contains(folder);
            rows.push((deep, folder, Some(open)));
            if open {
                self.walk(folder, deep + 1, rows);
            }
        }
        rows.extend(files.iter().map(|f| (deep, f.as_str(), None)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_opens_one_folder_at_a_time() {
        let mut tree = Tree::default();
        let paths = ["a/b/c.rs", "a/d.rs", "z.md"];
        let paths: Vec<String> = paths.map(String::from).to_vec();
        tree.fill(paths.clone());
        let seen = |tree: &Tree| -> Vec<String> {
            let rows = tree.rows();
            rows.iter()
                .map(|(deep, p, _)| format!("{deep}{p}"))
                .collect()
        };
        assert_eq!(seen(&tree), ["0a", "0z.md"]);
        tree.toggle("a".into());
        assert_eq!(seen(&tree), ["0a", "1a/b", "1a/d.rs", "0z.md"]);
        // Refreshed: open ones stay open.
        tree.fill(paths);
        tree.toggle("a/b".into());
        assert_eq!(seen(&tree)[2], "2a/b/c.rs");
        tree.toggle("a".into());
        assert_eq!(seen(&tree).len(), 2);
    }
}
