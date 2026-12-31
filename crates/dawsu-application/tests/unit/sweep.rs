use super::*;

#[test]
fn a_cleanup_whose_map_closed_still_says_why_nothing_was_removed() {
    let mut app = Application::headless();
    app.jobs.sweep_detached = true;
    app.shell.status = format!("Closed.{STILL_RUNNING}");
    let (send, receive) = std::sync::mpsc::channel();
    send.send(Outcome {
        closing: true,
        root: PathBuf::from("mapset"),
        to_pending: Vec::new(),
        finalized: None,
        pending: pending::Pending::default(),
        removed: Vec::new(),
        problem: Some("No unused sample files were removed. The recovery copy x.json could not be read.".into()),
        keep: None,
        opens: 0,
    })
    .unwrap();
    app.jobs.sweep = Some(receive);
    app.poll_sweep(false);
    assert!(app.shell.status.contains("x.json could not be read"), "{}", app.shell.status);
    assert!(!app.shell.status.contains("still finishing"), "{}", app.shell.status);
}

/// A storyboard in a subfolder is stamped too, from the file itself: an edit there stops
/// a cleanup, as an edit to a difficulty does.
#[test]
fn map_stamps_see_an_edit_to_a_subfolder_storyboard() {
    let scratch = dawsu_test_support::Scratch::new("sweep-stamps-subfolder");
    let root = scratch.path("mapset");
    std::fs::create_dir_all(root.join("sb")).unwrap();
    std::fs::write(
        root.join("Map.osu"),
        b"osu file format v14
",
    )
    .unwrap();
    std::fs::write(
        root.join("sb").join("Story.osb"),
        b"[Events]
",
    )
    .unwrap();
    let before = map_stamps(&root);
    assert_eq!(before.len(), 2, "{before:?}");
    std::fs::write(
        root.join("sb").join("Story.osb"),
        b"[Events]
Sprite,Foreground
",
    )
    .unwrap();
    assert_ne!(map_stamps(&root), before);
}
