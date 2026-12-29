//! The browser's folder tree, built from what an index's scan found (no second disk scan).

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

/// The folder tree of `entries`: only folders that hold audio, at any depth.
pub fn folder_tree(entries: &[MediaSampleEntry]) -> FolderNode {
    folder_tree_with(entries, &[])
}

/// The folder tree of `entries` and of the `folders` on disk, empty ones included
/// (`MediaPoolIndex::folders`). Backslashes in a `rel_path` count as separators.
pub fn folder_tree_with(entries: &[MediaSampleEntry], folders: &[String]) -> FolderNode {
    let mut root = FolderNode::default();
    for entry in entries {
        let rel = entry.rel_path.replace('\\', "/");
        root.file_count += 1;
        let mut parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
        parts.pop(); // the file name
        let mut node = &mut root;
        for part in parts {
            node = child(node, part);
            node.file_count += 1;
        }
    }
    for folder in folders {
        folder.split('/').filter(|part| !part.is_empty()).fold(&mut root, child);
    }
    sort(&mut root);
    root
}

/// The subfolder `name` of `node`, added when it is not there yet.
fn child<'a>(node: &'a mut FolderNode, name: &str) -> &'a mut FolderNode {
    let idx = node.children.iter().position(|c| c.name.eq_ignore_ascii_case(name)).unwrap_or_else(|| {
        let path = if node.path.is_empty() { name.to_string() } else { format!("{}/{name}", node.path) };
        node.children.push(FolderNode { name: name.to_string(), path, ..FolderNode::default() });
        node.children.len() - 1
    });
    &mut node.children[idx]
}

fn sort(node: &mut FolderNode) {
    node.children.sort_by(|a, b| compare_names(&a.name, &b.name));
    node.children.iter_mut().for_each(sort);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::tests::dated;

    #[test]
    fn the_tree_holds_every_audio_folder_with_counts_in_name_order() {
        let entries = ["b/x.wav", "a/y.wav", "a/Deep/z.wav", "a\\Deep\\w.wav", "root.wav", "Ü-Pack/ä.wav", "A/caps.wav"].map(|rel| dated(rel, 0));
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
    fn folders_without_samples_are_in_the_tree_with_none_counted() {
        let entries = [dated("Kicks/a.wav", 0)];
        let folders = ["Empty", "Empty/Deep", "Kicks", "Kicks/old"].map(String::from);
        let tree = folder_tree_with(&entries, &folders);
        assert_eq!(tree.file_count, 1);
        assert_eq!(tree.children.iter().map(|c| (c.path.as_str(), c.file_count)).collect::<Vec<_>>(), [("Empty", 0), ("Kicks", 1)]);
        assert_eq!(tree.find("Empty/Deep").unwrap().file_count, 0);
        assert_eq!(tree.find("Kicks/old").unwrap().path, "Kicks/old");
        assert_eq!(folder_tree_with(&[], &folders).children.len(), 2, "also with no sample at all");
    }
}
