use super::*;

#[test]
fn starter_manual_map_and_import_keep_the_source_unchanged() {
    use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map, palette_lock};
    use dawsu_hitsounding::drums::read_dawsudrum;
    let _guard = palette_lock();
    let scratch = dawsu_test_support::Scratch::new("starter-manual");
    let (path, _) = copy_synthetic_multi_diff(&scratch);
    let initial = std::fs::read(&path).unwrap();
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, path.clone());
    let app = &mut h.state_mut().app;
    let path = app.document().unwrap().path.clone();
    assert_eq!(std::fs::read(&path).unwrap(), initial);
    let mut drums = DrumView::for_editor();
    manual_kit(app, &mut drums, &path).unwrap();
    assign_note(app, &mut drums, &path, 0, Some(99)).unwrap();
    let saved = app.saved_drum_map().0.unwrap().to_owned();
    assert_eq!(read_dawsudrum(&saved).unwrap().rows[0].midi_note, Some(99));
    let file = scratch.path("manual.dawsudrum");
    std::fs::write(&file, saved).unwrap();
    assign_note(app, &mut drums, &path, 0, None).unwrap();
    drums.request_import(app, &path, &file, false).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        app.poll();
        if let Some(result) = drums.finish_import(app) {
            result.unwrap();
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(drums.active_map(app).unwrap().rows[0].midi_note, Some(99));
    assert_eq!(std::fs::read(path).unwrap(), initial);
}
