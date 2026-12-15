//! Headless `egui_kittest` smoke test for the top-bar Live Sync pill and settings popover.

use super::{build_harness, copy_synthetic_multi_diff, open_copied_map};
use dawsu_application::{SyncAudioRouting, SyncDirection};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::Queryable;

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

    harness.get_by_label("Auto-push edits to osu! (save + Ctrl+L)").click();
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
