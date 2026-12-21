//! KS-COV-T3: headless journeys through the Shared Base window and the sound set windows
//! (Place, Save selection, Sound set placement) on scratch copies only. No file picker opens.

use super::{CTRL, build_harness, copy_synthetic_multi_diff, open_copied_map, replace_focused_text, step_until};
use crate::Native;
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::path::Path;
use std::time::Duration;

/// Clicks the last node with `label` (a confirm button repeats the label of the button that asked).
fn click_last(harness: &mut Harness<'_, Native>, label: &str) {
    let node = harness.query_all_by_label(label).last().unwrap_or_else(|| panic!("missing {label:?}"));
    node.click();
    harness.run_steps(3);
}

fn has(harness: &Harness<'_, Native>, label: &str) -> bool {
    harness.query_by_label(label).is_some()
}

/// A short 16-bit mono PCM `.wav`, enough for a skin sample a sound set can copy.
fn wav() -> Vec<u8> {
    let samples: Vec<i16> = (0..64).map(|i| ((i % 16) * 1000) as i16).collect();
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&44_100u32.to_le_bytes());
    out.extend_from_slice(&88_200u32.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

fn write_skin(dir: &Path) {
    fs::create_dir_all(dir).expect("create skin dir");
    for bank in ["normal", "soft", "drum"] {
        for sound in ["hitnormal", "hitwhistle", "hitfinish", "hitclap"] {
            fs::write(dir.join(format!("{bank}-{sound}.wav")), wav()).expect("write skin wav");
        }
    }
}

#[test]
fn shared_base_window_captures_applies_edits_rules_and_volume_and_clears() {
    let scratch = Scratch::new("kittest-shared-base");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let target_before = fs::read(&target).expect("read target");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);

    harness.state_mut().shared_base.show_window();
    harness.run_steps(3);
    assert!(harness.state().shared_base.modal());
    assert!(has(&harness, "Use the Shared Base for this mapset"));

    // Overview: the first capture asks nothing; a second one asks before it replaces the Base.
    click_last(&mut harness, "Capture this difficulty as the Base");
    assert!(harness.state().app.shared_base_status().has_base, "capture makes a Base");
    click_last(&mut harness, "Capture this difficulty as the Base");
    assert!(has(&harness, "Replace the Shared Base?"));
    click_last(&mut harness, "Cancel");
    assert!(!has(&harness, "Replace the Shared Base?"));
    click_last(&mut harness, "Capture this difficulty as the Base");
    click_last(&mut harness, "Capture");
    assert!(!has(&harness, "Replace the Shared Base?"));

    click_last(&mut harness, "Use the Shared Base for this mapset");
    click_last(&mut harness, "Overwrite this difficulty's overrides");
    click_last(&mut harness, "Apply to this difficulty");
    assert!(harness.state().app.error().is_none());

    // Apply to all writes the other difficulty on disk (a scratch copy) after its question.
    click_last(&mut harness, "Apply to all difficulties");
    assert!(has(&harness, "Apply Shared Base to all difficulties?"));
    click_last(&mut harness, "Apply to all");
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy());
    assert_ne!(fs::read(&target).expect("read target"), target_before, "Apply to all writes the other difficulty");

    // Rules tab: the empty list and the rule form.
    click_last(&mut harness, "Rules");
    assert!(has(&harness, "No lane rules for this difficulty"));
    assert!(has(&harness, "Add rule"));

    // Volume tab: add a point, flip it to Ramp and back, delete it, add two and clear the curve.
    click_last(&mut harness, "Volume");
    assert!(has(&harness, "No volume curve: 100% everywhere"));
    click_last(&mut harness, "Add point at the playhead");
    assert_eq!(harness.state().app.shared_base_volume_envelope(None).points.len(), 1);
    let curve = |h: &egui_kittest::Harness<'_, crate::Native>| h.state().app.shared_base_volume_envelope(None).points[0].curve;
    assert_eq!(curve(&harness), dawsu_application::CurveKind::Step);
    click_last(&mut harness, "Step");
    assert_eq!(curve(&harness), dawsu_application::CurveKind::Linear);
    click_last(&mut harness, "Ramp");
    assert_eq!(curve(&harness), dawsu_application::CurveKind::Step);
    click_last(&mut harness, "Delete");
    assert!(harness.state().app.shared_base_volume_envelope(None).points.is_empty());
    click_last(&mut harness, "Add point at the playhead");
    harness.state_mut().app.seek(2000.0);
    harness.run_steps(2);
    click_last(&mut harness, "Add point at the playhead");
    assert_eq!(harness.state().app.shared_base_volume_envelope(None).points.len(), 2);
    click_last(&mut harness, "Clear curve");
    assert!(harness.state().app.shared_base_volume_envelope(None).points.is_empty());

    // Overview again: Clear asks, then forgets the Base.
    click_last(&mut harness, "Overview");
    harness.query_all_by_label("Clear Shared Base").next().expect("Clear button").click();
    harness.run_steps(3);
    assert!(has(&harness, "Clear Shared Base for this mapset?"));
    click_last(&mut harness, "Clear Shared Base");
    assert!(!harness.state().app.shared_base_status().has_base, "Clear forgets the Base");

    // The strip's questions open the window on the question; Close ends it.
    harness.state_mut().shared_base.confirm(crate::shared_base::Ask::ResetOverrides);
    harness.run_steps(3);
    assert!(has(&harness, "Reset overrides for this difficulty?"));
    click_last(&mut harness, "Reset overrides");
    click_last(&mut harness, "Close");
    assert!(!harness.state().shared_base.modal());
}

/// One circle with whistle and clap: Ctrl+A selects sounds at one time, as a sound set needs.
const ONE_MOMENT: &str = "\
osu file format v14

[General]
AudioFilename: audio.mp3
SampleSet: Normal
Mode: 0

[Metadata]
Title:Sets
Artist:dawsu!
Creator:Tests
Version:Sets

[Difficulty]
SliderMultiplier:1.4
SliderTickRate:1

[TimingPoints]
0,500,4,1,0,70,1,0

[HitObjects]
256,192,1000,1,10,0:0:0:0:
";

#[test]
fn sound_set_windows_save_place_and_edit_a_placement() {
    let scratch = Scratch::new("kittest-sound-sets");
    let mapset = scratch.path("mapset");
    fs::create_dir_all(&mapset).expect("create mapset");
    let map = mapset.join("dawsu! - Sets (Tests) [Sets].osu");
    fs::write(&map, ONE_MOMENT).expect("write map");
    let skin = scratch.path("skin");
    write_skin(&skin);
    let library = scratch.path("library");
    fs::create_dir_all(&library).expect("create library");

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);

    // No library folder yet: Place says where to set one; the placement window needs a placed set.
    harness.state_mut().app.update_preferences(|p| p.hitsound_library = None);
    {
        let native = harness.state_mut();
        native.sound_sets.open_place(&native.app);
    }
    harness.run_steps(3);
    assert!(harness.state().sound_sets.modal());
    assert!(has(&harness, "No hitsound library folder configured. Set one in Preferences › Folders, or use From file…"));
    click_last(&mut harness, "Close");
    assert!(!harness.state().sound_sets.modal());
    {
        let native = harness.state_mut();
        native.sound_sets.open_placement(&native.app, native.scene.as_ref());
    }
    harness.run_steps(2);
    assert!(!harness.state().sound_sets.modal(), "no placement selected: only a notice");
    assert!(has(&harness, "Select hits from a placed sound set first."));
    // The later dialog shares this notice's title. Don't depend on toast expiry or eviction.
    harness.state_mut().toasts = Default::default();

    harness.state_mut().app.update_preferences(|p| {
        p.hitsound_library = Some(library.clone());
        p.default_samples = skin.clone();
    });

    // Save selection: an empty name cannot save; Cancel closes; a named save writes the set.
    harness.key_press_modifiers(CTRL, egui::Key::A);
    harness.run_steps(2);
    harness.state_mut().sound_sets.open_save();
    harness.run_steps(3);
    assert!(has(&harness, "Save selection as sound set"));
    click_last(&mut harness, "Cancel");
    assert!(!harness.state().sound_sets.modal());
    harness.state_mut().sound_sets.open_save();
    harness.run_steps(3);
    let field = harness.query_all_by_role(egui::accesskit::Role::TextInput).last().expect("name field");
    field.click();
    harness.run_steps(2);
    replace_focused_text(&mut harness, "Kick and clap");
    click_last(&mut harness, "Save");
    assert!(!harness.state().sound_sets.modal(), "save closes the window (error: {:?})", harness.state().app.error());

    // Place: the saved set is listed, the filter hides it, and Place puts it at the playhead.
    {
        let native = harness.state_mut();
        native.sound_sets.open_place(&native.app);
    }
    step_until(&mut harness, Duration::from_secs(5), |n| n.app.sound_set_library().is_ok_and(|l| !l.reading && !l.sets.is_empty()));
    click_last(&mut harness, "Refresh");
    assert!(has(&harness, "Kick and clap"), "the saved set is listed");
    let filter = harness.query_all_by_role(egui::accesskit::Role::TextInput).last().expect("filter field");
    filter.click();
    harness.run_steps(2);
    replace_focused_text(&mut harness, "zzz");
    assert!(has(&harness, "No matching sound sets."));
    replace_focused_text(&mut harness, "kick");
    assert!(has(&harness, "Kick and clap"));
    harness.state_mut().app.seek(2000.0);
    harness.run_steps(2);
    click_last(&mut harness, "Place");
    step_until(&mut harness, Duration::from_secs(5), |n| !n.app.is_busy() && !n.sound_sets.modal());

    // The placement window: volume, Reset, Unlink.
    step_until(&mut harness, Duration::from_secs(5), |n| n.scene.as_ref().is_some_and(|s| s.placement.is_some()));
    {
        let native = harness.state_mut();
        native.sound_sets.open_placement(&native.app, native.scene.as_ref());
    }
    harness.run_steps(3);
    assert!(harness.state().sound_sets.modal(), "a selected placement opens its window");
    assert!(has(&harness, "Sound set placement"));
    click_last(&mut harness, "Reset");
    click_last(&mut harness, "Unlink");
    assert!(!harness.state().sound_sets.modal(), "Unlink closes the window");
}
