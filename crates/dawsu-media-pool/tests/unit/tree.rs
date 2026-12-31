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
