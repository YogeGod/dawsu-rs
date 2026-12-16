//! Headless `egui_kittest` smoke test for the top-bar Live Sync pill and settings popover.

use super::{build_harness, copy_synthetic_multi_diff, open_copied_map};
use dawsu_application::{SyncAudioRouting, SyncDirection};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::Queryable;

#[test]
fn same_path_reload_refreshes_song_snap_lines_and_inspector() {
    let scratch = Scratch::new("live-sync-object-cache");
    let source = scratch.path("Objects.osu");
    let map = "osu file format v14\n[General]\nMode: 0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    std::fs::write(&source, map).unwrap();
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, source.clone());
    assert_eq!(h.state().song.snap_objects, [1000.0]);
    let generation = h.state().app.document_generation();
    std::fs::write(&source, map.replace("1000,1", "1500,1")).unwrap();
    h.state_mut().app.reload_from_disk();
    super::step_until(&mut h, std::time::Duration::from_secs(10), |n| n.app.document_generation() != generation && !n.app.is_busy());
    h.run_steps(2);
    assert_eq!(h.state().song.snap_objects, [1500.0]);
    assert_eq!(h.state().inspector.objects, [1500.0]);
}

#[test]
fn live_sync_top_bar_pill_and_popover_update_all_preferences() {
    let scratch = Scratch::new("kittest-live-sync-popover");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    // Use an unused loopback port so a developer's live tosu daemon on 24050 cannot change popover layout mid-test.
    harness.state_mut().app.update_preferences(|p| p.live_sync_port = 1);
    harness.run_steps(3);

    // Defaults before interacting.
    assert!(!harness.state().app.preferences().live_sync_enabled);
    assert_eq!(harness.state().app.preferences().live_sync_direction, SyncDirection::Bidirectional);
    assert_eq!(harness.state().app.preferences().live_sync_audio_routing, SyncAudioRouting::SongInOsu);
    assert!(harness.state().app.preferences().live_sync_control_osu_play);
    assert!(harness.state().app.preferences().live_sync_auto_push_edits);
    assert!(!harness.state().app.preferences().live_sync_auto_switch_diff);

    // Click the top-bar Live Sync pill to open its popover.
    harness.get_by_role_and_label(egui::accesskit::Role::Button, "Live Sync").click();
    harness.run_steps(3);

    // Enable toggle renders and updates preferences.
    assert!(harness.query_by_label("Enable Live Sync").is_some(), "Enable Live Sync toggle should render");
    harness.get_by_label("Enable Live Sync").click();
    harness.run_steps(3);
    assert!(harness.state().app.preferences().live_sync_enabled, "Enable Live Sync must persist enabled=true");

    // Direction choices render and update preferences.
    for (label, expected) in
        [("Follow osu!", SyncDirection::FollowOsu), ("Edits only", SyncDirection::EditsOnly), ("Bidirectional", SyncDirection::Bidirectional)]
    {
        harness.get_by_label(label).click();
        harness.run_steps(2);
        assert_eq!(harness.state().app.preferences().live_sync_direction, expected, "direction choice {label:?}");
    }

    // All 3 Audio Routing choices render and update preferences.
    for (label, expected) in [
        ("All audio in dawsu!", SyncAudioRouting::AllInDawsu),
        ("Visual follow only", SyncAudioRouting::VisualOnly),
        ("Song in osu!stable", SyncAudioRouting::SongInOsu),
    ] {
        harness.get_by_label(label).click();
        harness.run_steps(2);
        assert_eq!(harness.state().app.preferences().live_sync_audio_routing, expected, "audio routing choice {label:?}");
    }

    // Offset slider renders and Reset 0 ms button resets non-zero offset back to 0 ms.
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Slider, "Sync offset").is_some(), "Sync offset slider should render");
    harness.state_mut().app.set_live_sync_offset_ms(25.0);
    harness.run_steps(2);
    assert!((harness.state().app.preferences().live_sync_offset_ms - 25.0).abs() < 1e-4);
    harness.get_by_label("Reset 0 ms").click();
    harness.run_steps(2);
    assert!((harness.state().app.preferences().live_sync_offset_ms).abs() < 1e-4, "Reset 0 ms button should zero sync offset");

    // Bidirectional Play/Pause & Auto-push edits default on and can be toggled off cleanly.
    harness.get_by_label("Control osu! Play/Pause (focuses osu!)").click();
    harness.run_steps(2);
    assert!(!harness.state().app.preferences().live_sync_control_osu_play);

    harness.get_by_label("Auto-save edits while paused").click();
    harness.run_steps(2);
    assert!(!harness.state().app.preferences().live_sync_auto_push_edits);

    harness.get_by_label("Auto-switch difficulty when clean").click();
    harness.run_steps(2);
    assert!(harness.state().app.preferences().live_sync_auto_switch_diff);

    // Disable Live Sync before test teardown so background loopback sockets stop cleanly.
    harness.get_by_label("Enable Live Sync").click();
    harness.run_steps(2);
    assert!(!harness.state().app.preferences().live_sync_enabled);
}

#[test]
fn live_sync_mimics_osu_wheel_and_centering_only_while_synced_and_restores_daw_behavior_when_off() {
    let scratch = Scratch::new("kittest-live-sync-osu-scroll");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().app.update_preferences(|p| {
        p.live_sync_port = 1;
        p.key_preset = "DAW".into();
        p.follow = false;
    });
    harness.state_mut().app.set_snap_options(true, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
    harness.state_mut().app.seek(1_000.0);
    harness.run_steps(3);

    let follow_before = harness.state().follow;
    assert_eq!(harness.state().app.preferences().key_preset, "DAW");
    assert!(!harness.state().view.center_on_playhead);

    // Activate Synced Live Sync (without spawning background readers/sockets):
    // timeline must center on playhead and plain wheel must seek beat-snapped without changing saved prefs.
    harness.state_mut().app.set_live_sync_synced_for_tests(true, false);
    harness.run_steps(3);
    assert!(harness.state().view.center_on_playhead, "Live Sync must center playhead while synced");
    assert_eq!(harness.state().app.preferences().key_preset, "DAW", "saved key_preset must never be mutated");
    assert_eq!(harness.state().follow.mode, follow_before.mode, "saved follow.mode must stay untouched");
    assert_eq!(harness.state().follow.centre, follow_before.centre, "saved follow.centre must stay untouched");

    // Hover the center of the timeline grid and scroll wheel down (negative dy -> seekForward).
    let timeline_center = egui::pos2(720.0, 360.0);
    let pos_before = harness.state().app.position_ms();
    let row_scroll_before = harness.state().view.row_scroll;
    harness.input_mut().events.push(egui::Event::PointerMoved(timeline_center));
    harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -1.0),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    harness.run_steps(3);
    assert!(
        harness.state().app.position_ms() > pos_before + 1.0,
        "plain wheel while Synced must step playhead forward like osu! (before={pos_before}, after={})",
        harness.state().app.position_ms()
    );
    assert!((harness.state().view.row_scroll - row_scroll_before).abs() < 1e-3, "plain wheel while Synced must not scroll lanes");

    // Turn Live Sync OFF -> normal DAW editor behavior returns immediately with zero pref corruption.
    harness.state_mut().app.set_live_sync_synced_for_tests(false, false);
    harness.run_steps(3);
    assert!(!harness.state().view.center_on_playhead, "Sync OFF must stop forcing playhead centering");
    assert_eq!(harness.state().app.preferences().key_preset, "DAW");
    assert_eq!(harness.state().follow.mode, follow_before.mode);
    assert_eq!(harness.state().follow.centre, follow_before.centre);

    let pos_after_off = harness.state().app.position_ms();
    harness.input_mut().events.push(egui::Event::PointerMoved(timeline_center));
    harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -1.0),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    harness.run_steps(3);
    assert!(
        (harness.state().app.position_ms() - pos_after_off).abs() < 1e-3,
        "plain wheel after Sync OFF in DAW preset must NOT move playhead (was {pos_after_off}, got {})",
        harness.state().app.position_ms()
    );
}
