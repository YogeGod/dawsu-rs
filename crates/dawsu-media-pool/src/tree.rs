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
#[path = "../../../tests/crates/dawsu-media-pool/unit/tree.rs"]
mod tests;
