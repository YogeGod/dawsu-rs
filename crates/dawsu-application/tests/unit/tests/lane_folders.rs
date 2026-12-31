//! Folder drag-reorder (P2-04 S5, seam 1): `reorder_folders` writes `LaneLayout::folder_order`
//! as one non-dirty undo step, kept in the session, and undo / redo / history jumps follow it.
use super::*;

const MAP: &[u8] = b"osu file format v14\r\n[General]\r\nMode:0\r\n[TimingPoints]\r\n0,500,4,2,1,75,1,0\r\n[HitObjects]\r\n256,192,1000,1,8,0:0:0:75:\r\n";

fn folders(app: &Application) -> Vec<String> {
    app.document().unwrap().lane_layout.clone().unwrap_or_default().folder_order
}

#[test]
fn folder_order_is_one_undo_step_and_is_saved() {
    let scratch = Scratch::new("folder-order");
    let path = scratch.path("map.osu");
    let other = scratch.path("other.osu");
    std::fs::write(&path, MAP).unwrap();
    std::fs::write(&other, MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, path.clone());
    app.reorder_folders(vec!["drum".into(), "soft".into(), "normal".into()]).unwrap();
    assert_eq!(folders(&app), vec!["drum", "soft", "normal"]);
    assert!(!app.is_dirty(), "reordering folders does not touch the map");
    app.command("undo");
    assert_ne!(folders(&app), vec!["drum", "soft", "normal"], "one undo puts the old order back");
    app.command("redo");
    assert_eq!(folders(&app), vec!["drum", "soft", "normal"]);
    open(&mut app, other);
    open(&mut app, path);
    assert_eq!(folders(&app), vec!["drum", "soft", "normal"], "the order is kept with the session");
}

#[test]
fn folder_reorder_follows_a_history_jump() {
    let scratch = Scratch::new("folder-order-jump");
    let path = scratch.path("map.osu");
    std::fs::write(&path, MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, path);
    // A fresh map has no saved layout; the normalised default order is Normal, Soft, Drum.
    let before = vec!["normal".to_string(), "soft".into(), "drum".into()];
    app.reorder_folders(vec!["soft".into(), "normal".into(), "drum".into()]).unwrap();
    app.reorder_folders(vec!["drum".into(), "normal".into(), "soft".into()]).unwrap();
    app.go_to_history(0);
    assert_eq!(folders(&app), before, "jumping to the start restores the first order");
    let end = app.document().unwrap().composer.history.steps().len();
    app.go_to_history(end);
    assert_eq!(folders(&app), vec!["drum", "normal", "soft"]);
}
