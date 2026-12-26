//! Gate (UI state from a worker job, class ui-state): a new sample preset job must clear the
//! previous job's unread status, so a window that opens again never shows a stale status line.
//!
//! Why: Drum Map Setup's "Sample presets" section reads `Application::take_sample_preset_result`
//! only while the window draws. A Save as or Delete that finishes after the user closes the
//! window leaves its result in the app. On the next open the section starts a `Refresh` and then
//! takes the result: if the new job did not clear the old result, the old job's message shows as
//! if it were new (R-I129-S3S4 review, `apps/native/src/drum_setup_presets.rs:76` at `075de07`).
//! `spawn_preset_job` clears the slot (`jobs.result = None`); this test keeps it that way.
//!
//! The check drives the application the way the window does, with no UI: seed a preset, list,
//! Delete it, let the job finish unread ("window closed"), then list again ("window opens").

use dawsu_application::{
    Application,
    drum_view::{DrumMapAction, DrumView},
    drum_view_presets::PresetAction,
};
use dawsu_hitsounding::drums::{DrumAudio, DrumMap, DrumRow, write_dawsudrum};
use dawsu_test_support::{Scratch, wav16, workspace_root};
use std::fs;
use std::path::Path;

fn wait_for_preset_job(app: &mut Application) {
    crate::until(app, "the preset job", |app| !app.sample_preset_job_running());
}

/// Writes one sample preset into the app's data folder; returns its id.
fn seed_preset(data_root: &Path) -> String {
    let id = "e5000000-0000-4000-8000-000000000001";
    let slot = "Skin|drum-hitnormal".to_string();
    let row = DrumRow {
        id: "e5000000-0000-4000-8000-000000000002".into(),
        name: "Kick".into(),
        lane: None,
        slot: Some(slot.clone()),
        midi_note: None,
        choke_group: None,
        input_note: None,
        midi_channel: None,
        strength: None,
        input_velocity: None,
        snap_divisor: None,
        muted: false,
        piece: None,
        kind: dawsu_hitsounding::drums::DrumKind::Kick,
        color: None,
    };
    let audio = DrumAudio { lane: slot.clone(), slot, bytes: wav16(44_100, 1, &[1000; 64]) };
    let preset = DrumMap { id: id.into(), name: "Stale kit".into(), rows: vec![row], audio: vec![audio] };
    let dir = data_root.join("drum-maps").join("sample-presets");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(format!("{id}.dawsudrum")), write_dawsudrum(&preset).unwrap()).unwrap();
    id.into()
}

#[test]
fn a_new_preset_job_drops_the_last_jobs_unread_status() {
    let scratch = Scratch::new("gate-stale-job-status");
    let data_root = scratch.path("data");
    let id = seed_preset(&data_root);
    let folder = scratch.path("mapset");
    fs::create_dir_all(&folder).unwrap();
    let map = folder.join("dawsu! - Stale Status (Tests) [Test].osu");
    let fixture = workspace_root().join("tests/fixtures/save-pack/synthetic/custom-samples-and-edges.osu");
    fs::copy(&fixture, &map).unwrap();

    let mut app = Application::headless_with_projects(data_root);
    app.request_open(map);
    crate::poll_until_idle(&mut app);
    assert!(app.error().is_none(), "{:?}", app.error());
    let map = app.document().expect("the map opens").path.clone();
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.ensure_initialized(&mut app, &map).unwrap();

    // The window opens: it lists the presets.
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::Preset(PresetAction::Refresh)).unwrap();
    wait_for_preset_job(&mut app);
    assert!(app.sample_presets().iter().any(|p| p.id == id), "the seeded preset is listed");

    // Delete, then the window closes: the job finishes and nobody reads its status.
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::Preset(PresetAction::Delete { id })).unwrap();
    wait_for_preset_job(&mut app);

    // The window opens again: it lists the presets, then reads the status line.
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::Preset(PresetAction::Refresh)).unwrap();
    assert_eq!(app.take_sample_preset_result(), None, "the reopened window must not show the closed window's Delete status");
    wait_for_preset_job(&mut app);
    assert_eq!(app.take_sample_preset_result(), None, "a Refresh reports no status line");
}
