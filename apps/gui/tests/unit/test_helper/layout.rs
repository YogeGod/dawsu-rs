use super::*;
use dawsu_test_support::Scratch;

#[test]
fn layout_round_trips_and_a_broken_file_reads_as_none() {
    let scratch = Scratch::new("helper-layout");
    let root = scratch.path("test-helper");
    std::fs::create_dir_all(&root).unwrap();
    assert_eq!(load(&root), None, "no file yet");
    let layout = Layout::new(Some(pos2(120.5, 40.0)), true);
    save(&root, &layout).unwrap();
    assert_eq!(load(&root), Some(layout));
    assert_eq!(load(&root).unwrap().mascot_at(), Some(pos2(120.5, 40.0)));
    std::fs::write(root.join(FILE), b"{\"mascot\":[1.0,").unwrap();
    assert_eq!(load(&root), None, "a broken file is ignored");
    std::fs::write(root.join(FILE), b"{\"open\":true}").unwrap();
    assert_eq!(load(&root), Some(Layout { mascot: None, open: true }), "a missing mascot is the corner");
}
