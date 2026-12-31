use super::encode_clip_wav16;
use crate::Application;
use dawsu_test_support::Scratch;

/// One circle, opened with a data folder of its own.
fn opened(name: &str) -> (Scratch, Application) {
    let scratch = Scratch::new(name);
    let map = scratch.path("Artist - Song (Me) [Hard].osu");
    std::fs::write(
        &map,
        "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n\
             [TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
    )
    .unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map);
    crate::tests::until(&mut app, "the map", |app| !app.is_busy());
    (scratch, app)
}

#[test]
fn encode_clip_wav16_roundtrips_and_sanitizes_non_finite_samples() {
    let clip = dawsu_audio::AudioClip { samples: vec![0.0, 0.5, -0.5, f32::NAN, f32::INFINITY, -2.0], channels: 2, sample_rate: 44_100 };
    let wav = encode_clip_wav16(&clip).expect("valid wav16");
    let decoded = dawsu_audio::decode_bytes(wav, Some("wav")).expect("decodes wav16");
    assert_eq!(decoded.channels, 2);
    assert_eq!(decoded.sample_rate, 44_100);
    assert_eq!(decoded.samples.len(), 6);
    assert!(decoded.samples[3].abs() < 1e-4, "NaN must encode as silence");
    assert!(decoded.samples[4].abs() < 1e-4, "Inf must encode as silence");
    assert!((decoded.samples[1] - 0.5).abs() < 0.01);
    assert!((decoded.samples[5] + 1.0).abs() < 0.01);
}

#[test]
fn lane_reorder_undo_survives_max_history_evictions_from_normal_edits() {
    let (_scratch, mut app) = opened("lane-reorder-eviction");

    // Push 10 edits, then a lane reorder, then 250 more edits (> MAX_HISTORY_STEPS = 256)
    // so the oldest steps evict while the lane reorder remains inside the retained history.
    let push_noop = |app: &mut Application| {
        let doc = app.doc_session.document.as_mut().unwrap();
        let _ = doc.composer.history.apply::<(), ()>("Edit hit", false, |_| Ok(()));
    };
    for _ in 0..10 {
        push_noop(&mut app);
    }
    let reordered = vec!["Skin|normal-hitclap".to_owned(), "Skin|normal-hitnormal".to_owned()];
    app.reorder_lanes(reordered.clone()).unwrap();
    assert_eq!(app.document().unwrap().lane_layout().unwrap().lane_order, reordered);
    for _ in 0..250 {
        push_noop(&mut app);
    }
    assert!(app.document().unwrap().composer.history.evicted() > 0);
    // Undo the 250 edits, then undo the retained lane reorder.
    for _ in 0..250 {
        app.undo_with_layout().unwrap();
    }
    assert_eq!(app.document().unwrap().lane_layout().unwrap().lane_order, reordered);
    app.undo_with_layout().unwrap();
    assert!(
        app.document().unwrap().lane_layout().unwrap().lane_order.is_empty(),
        "undoing a retained lane reorder after MAX_HISTORY_STEPS evictions must restore prior order"
    );
    app.redo_with_layout().unwrap();
    assert_eq!(app.document().unwrap().lane_layout().unwrap().lane_order, reordered);
}

#[test]
fn show_lanes_reveals_multiple_hidden_lanes_in_one_undo_step() {
    let (_scratch, mut app) = opened("show-lanes-atomic");

    let map = app.document().unwrap().path.clone();
    let candidates = app.lane_add_candidates();
    assert!(candidates.len() >= 2, "expected at least 2 hidden skin candidates");
    let pick = vec![candidates[0].clone(), candidates[1].clone()];
    let added = app.show_lanes(&map, &pick).unwrap();
    assert_eq!(added, 2);
    for lane in &pick {
        assert!(!app.document().unwrap().composer.hitsounds().is_lane_hidden(lane));
    }
    // Single Undo hides both lanes together.
    app.undo_with_layout().unwrap();
    for lane in &pick {
        assert!(app.document().unwrap().composer.hitsounds().is_lane_hidden(lane));
    }
}

#[test]
fn set_folder_color_validates_persists_and_undoes_without_dirtying_osu() {
    let (_scratch, mut app) = opened("folder-color-undo");
    assert!(app.set_folder_color("invalid", Some("#ef4444")).is_err());
    assert!(app.set_folder_color("soft", Some("not-hex")).is_err());

    assert!(app.set_folder_color("soft", Some("#EF4444")).unwrap());
    assert!(!app.document().unwrap().composer.dirty(), "folder colour must not dirty the .osu file");
    assert_eq!(app.document().unwrap().lane_layout().unwrap().folder_colours.get("soft").map(String::as_str), Some("#ef4444"));

    // Undo restores default (no colour), Redo restores #ef4444.
    app.undo_with_layout().unwrap();
    assert!(!app.document().unwrap().lane_layout().unwrap().folder_colours.contains_key("soft"));
    app.redo_with_layout().unwrap();
    assert_eq!(app.document().unwrap().lane_layout().unwrap().folder_colours.get("soft").map(String::as_str), Some("#ef4444"));

    // Resetting clears it.
    assert!(app.set_folder_color("soft", None).unwrap());
    assert!(!app.document().unwrap().lane_layout().unwrap().folder_colours.contains_key("soft"));
}
