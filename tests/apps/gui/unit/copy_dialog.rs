use super::*;

fn dialog() -> CopyDialog {
    CopyDialog { open: true, targets: vec![(PathBuf::from("a [Hard].osu"), true), (PathBuf::from("a [Easy].osu"), false)], ..CopyDialog::default() }
}

#[test]
fn review_sends_the_picked_targets_and_tauri_s_defaults() {
    let (targets, options) = dialog().check().unwrap();
    assert_eq!(targets, [PathBuf::from("a [Hard].osu")]);
    assert_eq!(options, CopyOptions::default(), "Tauri's dialog defaults are CopyOptions' defaults");
}

#[test]
fn the_fields_map_onto_copy_options() {
    let d = CopyDialog {
        keep_unmatched: true,
        later_wins: true,
        ticks: true,
        mute: true,
        divisors: "1 2".into(),
        muted_divisors: "2".into(),
        muted_index: "7".into(),
        muted_set: 2,
        ..dialog()
    };
    let (_, o) = d.check().unwrap();
    assert_eq!(o.mode, CopyMode::OverwriteOnlyDefined);
    assert_eq!(o.collision_policy, CopyCollisionPolicy::LaterWins);
    assert!(o.copy_to_slider_ticks, "kept hits, hitsounds and sets copied");
    assert!(!CopyDialog { keep_unmatched: false, ticks: true, ..dialog() }.check().unwrap().1.copy_to_slider_ticks, "not when overwriting everything");
    assert_eq!((o.beat_divisors, o.muted_divisors, o.muted_index, o.muted_sample_set), (vec![1, 2], vec![2], Some(7), Some(SampleSet::Soft)));
}

#[test]
fn out_of_range_fields_give_tauri_s_messages() {
    assert_eq!(CopyDialog { targets: vec![(PathBuf::from("x"), false)], ..dialog() }.check().unwrap_err(), "Select at least one target difficulty.");
    assert_eq!(CopyDialog { leniency: 2000.0, ..dialog() }.check().unwrap_err(), "Match hits within goes from 0 to 1000 ms.");
    assert_eq!(CopyDialog { mute: true, divisors: "1, 0".into(), ..dialog() }.check().unwrap_err(), "Use positive whole numbers for beat divisors.");
    assert!(CopyDialog { mute: false, divisors: "junk".into(), ..dialog() }.check().is_ok(), "unused while muting is off");
    assert!(CopyDialog { mute: true, muted_index: "x".into(), ..dialog() }.check().is_err());
}

#[test]
fn validation_boundaries_and_toggle_gates_match_tauri() {
    assert_eq!(CopyDialog { start_index: 1, ..dialog() }.check().unwrap_err(), "The start index must be a whole number from 2 to 2147483647.");
    assert!(CopyDialog { start_index: 2, ..dialog() }.check().is_ok());
    assert!(CopyDialog { start_index: 2_147_483_647, ..dialog() }.check().is_ok());
    assert_eq!(CopyDialog { start_index: 2_147_483_648, ..dialog() }.check().unwrap_err(), "The start index must be a whole number from 2 to 2147483647.");

    for bad in [-0.1, 1000.1, f64::NAN, f64::INFINITY] {
        assert_eq!(CopyDialog { leniency: bad, ..dialog() }.check().unwrap_err(), "Match hits within goes from 0 to 1000 ms.");
    }
    assert!(CopyDialog { leniency: 0.0, ..dialog() }.check().is_ok());
    assert!(CopyDialog { leniency: 1000.0, ..dialog() }.check().is_ok());

    for bad in ["", ", ", "0", "+4", "-1", "4294967296"] {
        assert_eq!(
            CopyDialog { mute: true, divisors: bad.into(), ..dialog() }.check().unwrap_err(),
            "Use positive whole numbers for beat divisors.",
            "divisors={bad:?}"
        );
        assert_eq!(
            CopyDialog { mute: true, muted_divisors: bad.into(), ..dialog() }.check().unwrap_err(),
            "Use positive whole numbers for beat divisors.",
            "muted_divisors={bad:?}"
        );
    }
    let max_div = CopyDialog { mute: true, divisors: "4294967295".into(), muted_divisors: "4, 1, 3".into(), ..dialog() }.check().unwrap().1;
    assert_eq!((max_div.beat_divisors, max_div.muted_divisors), (vec![u32::MAX], vec![4, 1, 3]));
    assert!(CopyDialog { mute: false, divisors: "".into(), muted_divisors: "0".into(), ..dialog() }.check().is_ok());

    for bad in [-0.01, f64::NAN, f64::INFINITY] {
        assert_eq!(CopyDialog { mute: true, min_length: bad, ..dialog() }.check().unwrap_err(), "Enter a minimum slider length of 0 beats or more.");
    }
    assert_eq!(CopyDialog { mute: true, min_length: 0.0, ..dialog() }.check().unwrap().1.min_length, 0.0);
    assert_eq!(CopyDialog { mute: false, min_length: f64::NAN, ..dialog() }.check().unwrap().1.min_length, 0.5);

    assert_eq!(CopyDialog { mute: true, muted_index: "".into(), ..dialog() }.check().unwrap().1.muted_index, None);
    assert_eq!(CopyDialog { mute: true, muted_index: "   ".into(), ..dialog() }.check().unwrap().1.muted_index, None);
    assert_eq!(CopyDialog { mute: true, muted_index: "0".into(), ..dialog() }.check().unwrap().1.muted_index, Some(0));
    assert_eq!(CopyDialog { mute: true, muted_index: "4294967295".into(), ..dialog() }.check().unwrap().1.muted_index, Some(u32::MAX));
    for bad in ["4294967296", "+7", "-1", "1.5"] {
        assert_eq!(
            CopyDialog { mute: true, muted_index: bad.into(), ..dialog() }.check().unwrap_err(),
            "Enter a valid custom sample index, or leave it blank to keep the existing index.",
            "muted_index={bad:?}"
        );
    }
    assert_eq!(CopyDialog { mute: false, muted_index: "+7".into(), ..dialog() }.check().unwrap().1.muted_index, None);

    assert_eq!(CopyDialog { mute: false, muted_set: 3, ..dialog() }.check().unwrap().1.muted_sample_set, None);
    for (idx, want) in [(0, None), (1, Some(SampleSet::Normal)), (2, Some(SampleSet::Soft)), (3, Some(SampleSet::Drum)), (99, None)] {
        assert_eq!(CopyDialog { mute: true, muted_set: idx, ..dialog() }.check().unwrap().1.muted_sample_set, want);
    }

    let enabled = CopyDialog { keep_unmatched: true, hitsounds: true, sets: true, ticks: true, slides: true, ..dialog() }.check().unwrap().1;
    assert!((enabled.copy_to_slider_ticks, enabled.copy_to_slider_slides) == (true, true));
    for disabled in [
        CopyDialog { keep_unmatched: false, hitsounds: true, sets: true, ticks: true, slides: true, ..dialog() },
        CopyDialog { keep_unmatched: true, hitsounds: false, sets: true, ticks: true, slides: true, ..dialog() },
        CopyDialog { keep_unmatched: true, hitsounds: true, sets: false, ticks: true, slides: true, ..dialog() },
    ] {
        let o = disabled.check().unwrap().1;
        assert!(!o.copy_to_slider_ticks && !o.copy_to_slider_slides);
    }
}

#[test]
fn start_import_ticks_targets_and_submits_integrity_import_options() {
    let source = PathBuf::from("set/Song [Hitsounds].osu");
    let hard = PathBuf::from("set/Song [Hard].osu");
    let diffs = vec![source.clone(), hard.clone(), PathBuf::from("set/Song [Easy].osu")];
    let d = CopyDialog::import_from(&source, &diffs, std::slice::from_ref(&hard));
    assert!(d.open && d.import_mode);
    assert_eq!(d.targets.len(), 2, "every other difficulty is listed; the master is not");
    let (targets, options) = d.check().expect("a valid import dialog");
    assert_eq!(targets, vec![hard]);
    assert_eq!(options, dawsu_hitsounding::integrity::import_options(), "the dialog and the overview check use the same options");
    assert!(!CopyDialog::default().import_mode && !CopyDialog { open: true, ..CopyDialog::default() }.import_mode, "plain Copy is not import mode");
}

#[test]
fn colliding_target_labels_fall_back_to_file_names() {
    let a = PathBuf::from("dir/Song [Easy].osu");
    let b = PathBuf::from("dir/Song [Hard].osu");
    let c = PathBuf::from("dir/Song [Hard] - Copy.osu");
    let unique = [a.as_path(), b.as_path()];
    assert_eq!(display_label(&a, &unique), "Easy");
    assert_eq!(display_label(&b, &unique), "Hard");

    let colliding = [a.as_path(), b.as_path(), c.as_path()];
    assert_eq!(display_label(&a, &colliding), "Easy");
    assert_eq!(display_label(&b, &colliding), "Song [Hard].osu");
    assert_eq!(display_label(&c, &colliding), "Song [Hard] - Copy.osu");
}

#[test]
fn show_closes_when_open_document_changes_or_closes() {
    let scratch = dawsu_test_support::Scratch::new("copy-dialog-stale");
    let mut app = Application::with_data_root(scratch.path("data"));
    let ctx = egui::Context::default();
    let mut d = CopyDialog { source: PathBuf::from("a [Insane].osu"), ..dialog() };
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| d.show(ui.ctx(), &mut app));
    out.textures_delta.clear();
    assert!(!d.open);
}

#[test]
fn modal_stays_within_viewport_when_advanced_and_many_targets_are_open() {
    let ctx = egui::Context::default();
    crate::theme::apply(&ctx);
    let targets = (1..=15).map(|i| (PathBuf::from(format!("Song [Diff {i}].osu")), i == 1)).collect();
    let mut d = CopyDialog {
        open: true,
        source: PathBuf::from("Song [Source].osu"),
        targets,
        mute: true,
        fail: "Select at least one target difficulty.".into(),
        ..CopyDialog::default()
    };
    let raw = |w: f32, h: f32| egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))), ..Default::default() };

    let mut rect_720 = egui::Rect::NOTHING;
    for _ in 0..2 {
        let mut out = ctx.run_ui(raw(1280.0, 720.0), |ui| {
            rect_720 = d.draw_modal(ui.ctx(), false, true).0;
        });
        out.textures_delta.clear();
    }
    assert!(rect_720.width() <= 482.0, "720p width overflow: {:?}", rect_720);
    assert!(rect_720.height() <= 700.0, "720p height overflow: {:?}", rect_720);

    let mut rect_600 = egui::Rect::NOTHING;
    for _ in 0..2 {
        let mut out = ctx.run_ui(raw(800.0, 600.0), |ui| {
            rect_600 = d.draw_modal(ui.ctx(), false, true).0;
        });
        out.textures_delta.clear();
    }
    assert!(rect_600.width() <= 482.0, "600p width overflow: {:?}", rect_600);
    assert!(rect_600.height() <= 580.0, "600p height overflow: {:?}", rect_600);
}
