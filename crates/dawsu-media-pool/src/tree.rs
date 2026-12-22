//! The browser's folder tree, built from an index's `rel_path`s (no second disk scan). Only
//! folders that hold audio, at any depth, appear.

use crate::index::MediaSampleEntry;
use crate::query::compare_names;

/// One folder of the tree. The root node has an empty `name` and `path`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FolderNode {
    /// The folder's own name (`Kicks`).
    pub name: String,
    /// The folder's path under the place's root, `/` separators (`Drums/Kicks`).
    pub path: String,
    /// Audio files in this folder and all its subfolders.
    pub file_count: usize,
    /// Subfolders, ordered by name (case-insensitive).
    pub children: Vec<FolderNode>,
}

impl FolderNode {
    /// The node at `path` (`/` separators, ASCII case ignored), or `None`.
    pub fn find(&self, path: &str) -> Option<&FolderNode> {
        let path = path.trim_matches('/');
        if path.is_empty() {
            return Some(self);
        }
        let mut node = self;
        for part in path.split('/') {
            node = node.children.iter().find(|c| c.name.eq_ignore_ascii_case(part))?;
        }
        Some(node)
    }
}

/// Builds the folder tree of `entries`. Backslashes in a `rel_path` count as separators.
pub fn folder_tree(entries: &[MediaSampleEntry]) -> FolderNode {
    let mut root = FolderNode::default();
    for entry in entries {
        let rel = entry.rel_path.replace('\\', "/");
        root.file_count += 1;
        let mut parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
        parts.pop(); // the file name
        let mut node = &mut root;
        for part in parts {
            let idx = match node.children.iter().position(|c| c.name.eq_ignore_ascii_case(part)) {
                Some(i) => i,
                None => {
                    let path = if node.path.is_empty() { part.to_string() } else { format!("{}/{part}", node.path) };
                    node.children.push(FolderNode { name: part.to_string(), path, ..FolderNode::default() });
                    node.children.len() - 1
                }
            };
            node = &mut node.children[idx];
            node.file_count += 1;
        }
    }
    sort(&mut root);
    root
}

fn sort(node: &mut FolderNode) {
    node.children.sort_by(|a, b| compare_names(&a.name, &b.name));
    node.children.iter_mut().for_each(sort);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AudioCodec;

    fn entry(rel: &str) -> MediaSampleEntry {
        MediaSampleEntry {
            title: None,
            rel_path: rel.into(),
            file_name: rel.rsplit(['/', '\\']).next().unwrap().into(),
            size_bytes: 0,
            mtime_ms: 0,
            duration_ms: 0.0,
            sample_rate: 44_100,
            bit_depth: None,
            channels: 1,
            codec: AudioCodec::Wav,
        }
    }

    #[test]
    fn the_tree_holds_every_audio_folder_with_counts_in_name_order() {
        let entries = ["b/x.wav", "a/y.wav", "a/Deep/z.wav", "a\\Deep\\w.wav", "root.wav", "Ü-Pack/ä.wav", "A/caps.wav"].map(entry);
        let tree = folder_tree(&entries);
        assert_eq!(tree.file_count, 7);
        let names: Vec<&str> = tree.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["a", "b", "Ü-Pack"], "ASCII case folds into one folder; names sort case-insensitively");
        let a = tree.find("a").unwrap();
        assert_eq!(a.file_count, 4);
        let deep = tree.find("/A/deep/").unwrap();
        assert_eq!((deep.path.as_str(), deep.file_count), ("a/Deep", 2), "backslash paths join the same folder");
        assert!(deep.children.is_empty());
        assert_eq!(tree.find("Ü-Pack").unwrap().file_count, 1);
        assert!(tree.find("missing").is_none());
        assert_eq!(tree.find("").unwrap().file_count, 7);
    }

    #[test]
    fn an_empty_index_is_an_empty_root() {
        assert_eq!(folder_tree(&[]), FolderNode::default());
    }
}
