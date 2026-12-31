use super::*;

/// Tauri's inspector-v2 cases: a mixed volume sits at its middle; custom-file-only selections
/// cannot take a sample set; a mixed set marks every pill.
#[test]
fn mixed_volumes_and_sets_read_as_tauri_s() {
    assert_eq!((volume_slider_value(80, 80), volume_slider_value(60, 80), volume_slider_value(61, 80)), (80, 70, 71));
    let standard = sample_set_pills(Some("soft"), false);
    assert!(standard[0].active && standard.iter().all(|p| !p.disabled && !p.mixed));
    let custom = sample_set_pills(None, true);
    assert!(custom.iter().all(|p| p.disabled) && custom[0].title.contains("Custom sample files"));
    assert!(sample_set_pills(Some("mixed"), false).iter().all(|p| p.mixed && !p.active));
}

/// Tauri's inspector-bookmarks test: newest first, the current step marked, later ones undone.
#[test]
fn history_rows_list_the_newest_step_first() {
    let steps: Vec<String> = ["Opened difficulty", "Draw hit", "Move 4 hits"].map(String::from).to_vec();
    let row = |label: &str, position, current, undone| HistoryRow { label: label.into(), position, current, undone };
    assert_eq!(history_rows(&steps, 1), vec![row("Move 4 hits", 2, false, true), row("Draw hit", 1, true, false), row("Opened difficulty", 0, false, false)]);
    assert!(history_rows(&[], 0).is_empty());
}
use crate::timeline::Row;

pub(crate) fn row(name: &str, set: &str, volumes: &[Option<i32>], selected: &[bool]) -> Row {
    Row {
        scene_row: 0,
        key: String::new(),
        members: vec![0],
        keys: Vec::new(),
        colour_key: String::new(),
        member_colour_keys: Vec::new(),
        colour: None,
        name: name.into(),
        caption: None,
        set: set.into(),
        icon: crate::lanes::LaneIcon::File,
        group: None,
        muted: false,
        solo: false,
        family: None,
        family_head: false,
        layer: false,
        can_add_layer: false,
        remove: None,
        can_replace: false,
        default_name: String::new(),
        hit_count: 0,
        source_key: String::new(),
        vst: None,
        gains: Vec::new(),
        on_object: Vec::new(),
        hits_ms: vec![0.0; volumes.len()],
        volumes: volumes.to_vec(),
        selected: selected.to_vec(),
        hit_colors: vec![None; volumes.len()],
        piece: None,
    }
}

#[test]
fn the_summary_reads_the_selected_hits() {
    let lanes = Lanes {
        rows: vec![
            row("Clap", "Soft", &[Some(60), Some(80), Some(100)], &[true, true, false]),
            row("Normal", "Soft · skin", &[Some(40)], &[false]),
            row("Whistle", "Drum", &[None, Some(70)], &[true, true]),
        ],
        ..Lanes::default()
    };
    // The muted hit (None) counts for no volume; the unselected 100% and 40% stay out.
    assert_eq!(selected_volume_range(&lanes), Some((60, 80)));
    assert_eq!(selected_sounds(&lanes), "Clap (Soft) +1");
    let none = Lanes { rows: vec![row("Clap", "Soft", &[Some(60)], &[false])], ..Lanes::default() };
    assert_eq!(selected_volume_range(&none), None);
    assert_eq!(selected_sounds(&none), "");
    // A drum row has no set.
    let drum = Lanes { rows: vec![row("Snare 2", "", &[Some(100)], &[true])], ..Lanes::default() };
    assert_eq!(selected_sounds(&drum), "Snare 2");
}

/// Tauri's velocity-lane test: the readout's velocity and its tier.
#[test]
fn the_drum_velocity_reads_as_tauri_s() {
    assert_eq!([0, 50, 80, 100].map(osu_volume_to_midi_velocity), [1, 64, 102, 127]);
    assert_eq!([50, 71, 72, 104, 105].map(velocity_tier), ["ghost", "ghost", "mid", "mid", "hard"]);
}

#[test]
fn change_volume_mode_defaults_labels_and_clamps_match_tauri() {
    assert_eq!(VolumeChangeMode::Absolute.label(), "Set all");
    assert_eq!(VolumeChangeMode::Relative.label(), "Relative");
    assert_eq!(VolumeChangeMode::Absolute.amount_label(), "Set to");
    assert_eq!(VolumeChangeMode::Relative.amount_label(), "Change by");
    assert_eq!(VolumeChangeMode::Absolute.clamp_amount(-10), 0);
    let default_state = ChangeVolumeState::default();
    assert_eq!(default_state.mode, VolumeChangeMode::Absolute);
    assert_eq!(default_state.amount, 100);
}

#[test]
fn volume_scope_mode_maps_backend_strings_and_hints() {
    assert_eq!(VolumeScopeMode::from_backend("hits"), VolumeScopeMode::SelectedHits);
    assert_eq!(VolumeScopeMode::from_backend("all"), VolumeScopeMode::AllLanes);
    assert_eq!(VolumeScopeMode::from_backend("selected"), VolumeScopeMode::SelectedLanes);
    assert_eq!(VolumeScopeMode::from_backend("unknown"), VolumeScopeMode::SelectedHits);
    assert_eq!(VolumeScopeMode::SelectedHits.hint(false), "Changes only the selected hits.");
    assert_eq!(VolumeScopeMode::AllLanes.hint(false), "Changes all sounds at the selected times.");
    assert_eq!(VolumeScopeMode::SelectedLanes.hint(true), "Changes selected lanes at the selected times.");
    assert_eq!(VolumeScopeMode::SelectedLanes.hint(false), "Select lanes to change their volume.");
}

#[test]
fn parse_move_start_skips_unchanged_clock_and_parses_new_time() {
    // Unchanged rounded clock string returns None so hits are not needlessly rounded.
    assert_eq!(parse_move_start("00:01.250", 1250.4), None);
    assert_eq!(parse_move_start("  00:01.250  ", 1250.0), None);
    assert_eq!(parse_move_start("00:02.500", 1250.0), Some(2500.0));
    assert_eq!(parse_move_start("01:45:7 (1,2) -", 1250.0), Some(105_007.0));
    assert_eq!(parse_move_start("01:45.7", 1250.0), Some(105_700.0));
    assert_eq!(parse_move_start("3000", 1250.0), Some(3000.0));
    assert_eq!(parse_move_start("3000.5", 1250.0), Some(3000.5));
    assert_eq!(parse_move_start("not a time", 1250.0), None);
}

#[test]
fn bookmark_rows_and_pick_resolution_match_tauri() {
    let marks = vec![(1000.0, Some("Intro".into())), (2500.0, None)];
    let rows = bookmark_rows(&marks, Some(2500.0));
    assert_eq!(
        rows,
        vec![
            BookmarkRow { time: 1000.0, label: "Intro".into(), clock: "00:01.000".into(), current: false },
            BookmarkRow { time: 2500.0, label: String::new(), clock: "00:02.500".into(), current: true },
        ]
    );

    let a = PathBuf::from("a.osu");
    let b = PathBuf::from("b.osu");
    assert_eq!(resolve_bookmark_pick(Some(&a), Some(&(a.clone(), 1000.0)), &marks), Some(1000.0));
    assert_eq!(resolve_bookmark_pick(Some(&b), Some(&(a.clone(), 1000.0)), &marks), None);
    assert_eq!(resolve_bookmark_pick(Some(&a), Some(&(a.clone(), 9999.0)), &marks), None);
}

#[test]
fn merge_priority_reordering_respects_bounds() {
    let mut slots = vec!["a".to_string(), "b".to_string(), "c".to_string()];
    assert_eq!(move_priority(&mut slots, 0, -1), None);
    assert_eq!(move_priority(&mut slots, 2, 1), None);
    assert_eq!(move_priority(&mut slots, 1, -1), Some(0));
    assert_eq!(slots, vec!["b", "a", "c"]);
    assert_eq!(move_priority(&mut slots, 0, 1), Some(1));
    assert_eq!(slots, vec!["a", "b", "c"]);
}

#[test]
fn parse_clock_rejects_overflowing_minutes() {
    let huge = format!("{}:00", "9".repeat(400));
    assert_eq!(parse_clock(&huge), None);
    assert_eq!(parse_move_start(&huge, 1000.0), None);
}

/// R-UX-COPY-POLISH-2: a failed Add or Rename keeps the bookmark dialog open with the typed
/// label and says why (it used to close and lose the label).
#[test]
fn a_failed_bookmark_add_keeps_the_dialog_and_the_label() {
    use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map};
    use egui_kittest::kittest::Queryable;
    let scratch = dawsu_test_support::Scratch::new("kittest-bookmark-add-error");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source.clone());
    let path = harness.state().app.document().expect("map open").path.clone();
    // Past the song's end, so `add_bookmark_at` refuses it.
    harness.state_mut().inspector.open_bookmark_modal(path.clone(), 1.0e9, false, String::new());
    harness.run_steps(2);
    harness.state_mut().inspector.bookmark_modal.as_mut().expect("dialog open").label = "Kiai start".into();
    harness.run_steps(1);
    harness.get_by_label("Add").click();
    harness.run_steps(3);
    let modal = harness.state().inspector.bookmark_modal.as_ref().expect("the dialog stays open after a failed Add");
    assert_eq!(modal.label, "Kiai start", "the typed label is kept");
    assert_eq!(modal.error.as_deref(), Some("Invalid bookmark time"));
    assert!(harness.query_by_label("Invalid bookmark time").is_some(), "the dialog shows why");

    // Rename of a bookmark that is gone fails the same way.
    harness.state_mut().inspector.bookmark_modal = None;
    harness.state_mut().inspector.open_bookmark_modal(path, 1234.0, true, "Drop".into());
    harness.run_steps(2);
    harness.get_by_label("Rename").click();
    harness.run_steps(3);
    let modal = harness.state().inspector.bookmark_modal.as_ref().expect("the dialog stays open after a failed Rename");
    assert_eq!((modal.label.as_str(), modal.error.as_deref()), ("Drop", Some("The bookmark is no longer present")));
}
