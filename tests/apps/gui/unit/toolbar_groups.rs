use super::*;

#[test]
fn narrow_groups_survive_a_write_and_a_broken_file_gives_none() {
    let dir = dawsu_test_support::Scratch::new("toolbar-groups-file");
    let root = dir.path("");
    let mut groups = ToolbarGroups::default();
    groups.narrow.insert("tools".into(), 80.0);
    groups.write(&root).unwrap();
    assert_eq!(ToolbarGroups::read(&root), groups);
    std::fs::write(dir.path(FILE), b"{ not json").unwrap();
    assert_eq!(ToolbarGroups::read(&root), ToolbarGroups::default(), "a broken file falls back to no narrow groups");
    std::fs::write(dir.path(FILE), br#"{"narrow":{"tools":-3.0,"vol":40.0}}"#).unwrap();
    assert_eq!(ToolbarGroups::read(&root).narrow.keys().collect::<Vec<_>>(), ["vol"], "a width under 0 is dropped");
}
