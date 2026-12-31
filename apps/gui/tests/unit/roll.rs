#[test]
fn large_roll_frame_shares_notes() {
    use crate::keysounds::{Note, Summary, Track};
    let notes = (0..5000)
        .map(|index| Note { index, start_ms: index as f64 * 50., end_ms: index as f64 * 50. + 40., pitch: 65, velocity: 80, ..Default::default() })
        .collect();
    let summary = Summary { active_track_id: Some(1), tracks: vec![Track { id: 1, notes, ..Default::default() }], ..Default::default() };
    let mut roll = super::Roll { summary: Some(summary.into()), ..Default::default() };
    let ctx = egui::Context::default();
    let rect = |x, y, w, h| Rect::from_min_size(Pos2::new(x, y), egui::vec2(w, h));
    let frame = Frame {
        side: rect(0., 0., 180., 450.),
        area: rect(180., 0., 1000., 450.),
        lower: rect(180., 450., 1000., 100.),
        start_ms: 0.,
        ms_per_px: 5.,
        marks: &[],
        objects: &[],
        snap: &SnapScene::default(),
        playhead_ms: 0.,
        playing: false,
        reduced_motion: true,
        draw_key: None,
        roll_tool: roll.tool,
        audition: false,
    };
    let mut render = || {
        let input = egui::RawInput { screen_rect: Some(rect(0., 0., 1180., 550.)), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| {
            assert!(show(ui, &mut roll, &frame, false).is_empty());
        });
        output.textures_delta.clear();
    };
    render();
    render();
    let snapshot = roll.summary.clone().unwrap();
    assert!(std::ptr::eq(snapshot.active().unwrap().notes.as_slice(), roll.notes()));
}

use super::*;

/// Tauri `syncToObjects`' toast body.
#[test]
fn sync_says_how_many_notes_moved() {
    assert_eq!(sync_text(&json!({ "syncedCount": 1, "unsyncedCount": 0 })), "1 note synced.");
    assert_eq!(sync_text(&json!({ "syncedCount": 4, "unsyncedCount": 2 })), "4 notes synced (2 not near an object).");
}

/// The session sends the active track's pedal holds with `start_ms` / `end_ms` keys.
#[test]
fn the_active_tracks_sustain_spans_are_read_from_the_answer() {
    let answer = json!({
        "activeTrackId": 2,
        "tracks": [
            { "id": 1, "sustainSpans": [{ "start_ms": 0.0, "end_ms": 100.0 }] },
            { "id": 2, "sustainSpans": [{ "start_ms": 500.0, "end_ms": 1500.0 }, { "start_ms": 9.0, "end_ms": 9.0 }] },
        ],
    });
    assert_eq!(sustain_spans_of(&answer), vec![(500.0, 1500.0)]);
    assert!(sustain_spans_of(&json!({ "tracks": [] })).is_empty());
}

#[test]
fn the_sustain_band_is_clipped_to_the_visible_roll() {
    let spans = [(0.0, 1000.0), (1500.0, 2000.0), (5000.0, 6000.0)];
    // 10 ms per pixel, the roll starts at 500 ms and spans x = 50..150 (500..1500 ms).
    assert_eq!(paint::sustain_band(&spans, 500.0, 10.0, 50.0, 150.0), vec![(50.0, 100.0)]);
    assert_eq!(paint::sustain_band(&spans, 0.0, 10.0, 0.0, 400.0), vec![(0.0, 100.0), (150.0, 200.0)]);
    assert!(paint::sustain_band(&spans, 500.0, 0.0, 50.0, 150.0).is_empty());
}

#[test]
fn another_track_shows_its_own_sustain_pedal_setting() {
    let scratch = dawsu_test_support::Scratch::new("roll-sustain-per-track");
    let (source, _) = crate::smoke_tests::copy_synthetic_multi_diff(&scratch);
    let mut app = Application::headless_with_projects(scratch.path("data"));
    crate::smoke_tests::open_without_window(&mut app, source);
    let mut roll = Roll::default();
    for name in ["Piano", "Bass"] {
        assert!(roll.send(&mut app, json!({ "kind": "add_track", "name": name })));
    }
    let ids: Vec<u64> = roll.summary.as_ref().unwrap().tracks.iter().map(|t| t.id).collect();
    app.set_keysound_sustain_pedal(ids[0], false).unwrap();
    roll.run(&mut app, Ask::SelectTrack(ids[0]));
    roll.refresh(&mut app);
    assert!(roll.sustain_off, "the pedal is off on the first track");
    // Nothing is drawn here, as with the Inspector hidden.
    roll.run(&mut app, Ask::SelectTrack(ids[1]));
    assert_eq!(roll.track_id(), Some(ids[1]));
    assert!(!roll.sustain_off, "the second track uses its pedal, but its band shows as off");
}
