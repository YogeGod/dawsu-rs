use crate::Application;
use crate::drum_sample_presets::save_preset;
use crate::drum_view::{DrumMapAction, DrumView};
use crate::drum_view_presets::PresetAction;
use crate::tests::{open, until};
use dawsu_foundation::SampleIdentity;
use dawsu_hitsounding::MomentId;
use dawsu_hitsounding::drums::DrumAudio;
use dawsu_test_support::Scratch;
use std::fs;

/// One normal hit with a clap, both on index-1 beatmap files.
const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nArtist:Test\nTitle:Drums\nVersion:Hard\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1500,1,8,1:1:1:0:\n";

/// A 16-bit mono WAV of `n` samples at `level`.
fn wav(n: usize, level: i16) -> Vec<u8> {
    dawsu_test_support::wav16(44_100, 1, &vec![level; n])
}

#[test]
fn compact_drum_backing_skips_sibling_reservations_and_reuses_the_current_take() {
    use dawsu_foundation::{Hitsound, SampleSet};
    let scratch = Scratch::new("compact-apply");
    let dir = scratch.path("map");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Test - Drums (Me) [Hard].osu");
    fs::write(&path, MAP).unwrap();
    fs::write(dir.join("drum-hitnormal36.wav"), wav(128, 1200)).unwrap();
    fs::write(dir.join("sibling.osu"), MAP.replace("1:1:1:0:", "1:1:3:0:")).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path);
    let target = |index| crate::drum_library::drum_osu_target(SampleSet::Drum, Hitsound::Normal, index);
    let staged = |level| crate::lane_edit::stage_sample_bytes("wav", wav(128, level)).unwrap();
    let row = app.document().unwrap().composer.lanes.iter().position(|l| *l == target(0)).unwrap();
    let first = app.replace_lane_with_staged(row, staged(2300), None).unwrap();
    assert_eq!(first, target(2));
    let current = app.document().unwrap().composer.lanes.iter().position(|l| *l == first).unwrap();
    assert_eq!(app.replace_lane_with_staged(current, staged(2300), None).unwrap(), first);
    assert_eq!(app.replace_lane_with_staged(current, staged(3200), None).unwrap(), target(4));
    assert_eq!(fs::read(dir.join("drum-hitnormal36.wav")).unwrap(), wav(128, 1200));
}

/// PR #249 review: Drum Map Setup applies from Hitsounds mode, where the app keeps no drum row
/// groups. An alias row (two lanes on one sample) must still replace every merged lane.
#[test]
fn apply_from_hitsounds_mode_replaces_every_merged_lane_of_an_alias_row() {
    let scratch = Scratch::new("apply-preset-alias-drums-off");
    let folder = scratch.path("mapset");
    fs::create_dir_all(&folder).unwrap();
    // The normal and the clap play the one sample: they merge into one drum row.
    let shared = wav(64, 4321);
    fs::write(folder.join("normal-hitnormal.wav"), &shared).unwrap();
    fs::write(folder.join("normal-hitclap.wav"), &shared).unwrap();
    let path = folder.join("Test - Drums (Me) [Hard].osu");
    fs::write(&path, MAP).unwrap();
    let root = scratch.path("data");
    fs::create_dir_all(&root).unwrap();
    let mut app = Application::headless_with_projects(root);
    open(&mut app, path);
    let map = app.document().unwrap().path.clone();
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.ensure_initialized(&mut app, &map).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();
    let assign = DrumMapAction::AssignRow { row_index: 0, lane_key: Some("BeatmapFile|normal-hitclap.wav".into()) };
    drums.apply_action_and_sync(&mut app, &map, assign).unwrap();
    // Back to Hitsounds mode, as Window > Drum Map leaves it.
    drums.toggle(&app, &map, false).unwrap();
    drums.sync_app(&mut app);
    assert!(app.editor_view.drum_row_groups.is_none(), "the Drums view is off");
    let rows = drums.rows_even_when_off(&app).unwrap().1.drum_rows.unwrap();
    assert!(rows.iter().any(|r| r.rows.len() > 1), "an alias row merges two lanes: {rows:?}");
    let before: Vec<SampleIdentity> = app.document().unwrap().composer.hitsounds().moment(MomentId(0)).hits().cloned().collect();
    assert_eq!(before.len(), 2, "{before:?}");

    let audio = DrumAudio { lane: "Skin|normal-hitclap".into(), slot: "Skin|normal-hitclap".into(), bytes: wav(32, 5000) };
    let id = save_preset(app.data_root(), "Kit", &[], vec![audio]).unwrap().0;
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::Preset(PresetAction::Apply { id })).unwrap();
    until(&mut app, "the preset job", |a| !a.sample_preset_job_running());
    assert_eq!(app.take_sample_preset_result().expect("the job reports"), Ok("Applied 1 of 1 samples.".into()));
    let hits: Vec<SampleIdentity> = app.document().unwrap().composer.hitsounds().moment(MomentId(0)).hits().cloned().collect();
    assert_eq!(hits.len(), 1, "both merged lanes play the one new sample: {hits:?}");
    assert!(!hits.iter().any(|h| before.contains(h)), "no merged lane keeps the old sample: {hits:?}");
}

/// R-I129-FU1: Save with samples is refused while a preset job runs, and writes no file.
#[test]
fn save_with_samples_is_refused_while_a_preset_job_runs() {
    let scratch = Scratch::new("export-preset-while-busy");
    let folder = scratch.path("mapset");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("Test - Drums (Me) [Hard].osu");
    fs::write(&path, MAP).unwrap();
    let root = scratch.path("data");
    fs::create_dir_all(&root).unwrap();
    let mut app = Application::headless_with_projects(root);
    open(&mut app, path);
    let map = app.document().unwrap().path.clone();
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.ensure_initialized(&mut app, &map).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();
    let audio = DrumAudio { lane: "Skin|normal-hitclap".into(), slot: "Skin|normal-hitclap".into(), bytes: wav(32, 5000) };
    let id = save_preset(app.data_root(), "Kit", &[], vec![audio]).unwrap().0;

    app.refresh_sample_presets().unwrap();
    assert!(app.sample_preset_job_running());
    // The window-close guard (apps/gui/src/closing.rs) refuses while `is_busy()`.
    assert!(app.is_busy(), "a preset job in flight must block closing");
    let out = scratch.path("kit.dawsudrum");
    let export = DrumMapAction::Preset(PresetAction::Export { id, path: out.clone() });
    let err = drums.apply_action_and_sync(&mut app, &map, export).unwrap_err();
    assert!(err.contains("Wait for the current sample preset job"), "{err}");
    until(&mut app, "the preset job", |a| !a.sample_preset_job_running());
    assert!(!app.is_busy());
    assert!(!out.exists(), "a refused save writes no file");
}
