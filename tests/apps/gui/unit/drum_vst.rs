use super::*;
use dawsu_test_support::Scratch;

#[test]
fn installed_status_formats_counts() {
    assert_eq!(format_installed_status(0), "No VST3 plug-ins found in the system VST3 folder. Use Browse… to pick one.");
    assert_eq!(format_installed_status(1), "Found 1 installed VST3 plug-in in your VST3 folder.");
    assert_eq!(format_installed_status(3), "Found 3 installed VST3 plug-ins in your VST3 folder.");
}

#[test]
fn installed_scan_runs_on_background_thread_and_populates_state() {
    let scratch = Scratch::new("native-drum-vst-scan");
    let dir = scratch.path("vst3");
    std::fs::create_dir_all(dir.join("DemoDrums.vst3")).unwrap();
    let mut state = DrumVstWindow::default();
    start_installed_scan(&mut state, vec![dir]);
    assert!(state.scan_rx.is_some());
    assert_eq!(state.status, "Scanning VST3 folder…");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while poll_installed_scan(&mut state) {
        assert!(std::time::Instant::now() < deadline, "background scan should finish");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(state.scan_rx.is_none());
    let list = state.installed.as_ref().expect("scan completed");
    assert_eq!(list.len(), 1);
    assert!(list[0].0.contains("DemoDrums"));
    assert_eq!(state.status, "Found 1 installed VST3 plug-in in your VST3 folder.");
}

/// UX review M6 and Q-REV-4: Load runs on the worker (the UI stays live), and a load that fails
/// is shown as an error, not in the muted color of a success line.
#[test]
fn kittest_a_failed_load_is_shown_as_an_error() {
    use crate::smoke_tests::{build_harness, copy_fixture_map, open_copied_map, settle_jobs};
    use egui_kittest::kittest::Queryable;

    let scratch = Scratch::new("kittest-drum-vst-load-error");
    let map_path = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Vst Error (Tests) [Test].osu");
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map_path);
    settle_jobs(&mut harness, "before opening VST3 Settings & State");
    harness.state_mut().drum_vst.show();
    harness.run_steps(3);
    assert!(
        harness.query_by_label_contains("Lane samples play: no VST3 drum instrument loaded.").is_some(),
        "the window names the off state as the other pickers do"
    );
    // Load waits for the VST3 folder scan the window starts.
    for _ in 0..500 {
        harness.run_steps(1);
        if harness.state().drum_vst.scan_rx.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    harness.state_mut().drum_vst.picked = Some(scratch.path("Missing Drums.vst3"));
    harness.run_steps(1);
    // The long scratch path widens the picker, so Load sits past the window's edge here: press
    // it the way a screen reader does.
    harness.query_all_by_label("Load").last().expect("the window's Load").click_accesskit();
    harness.run_steps(1);
    assert!(harness.state().drum_vst.load.is_running() || harness.state().drum_vst.status_error, "Load starts the load");
    for _ in 0..500 {
        harness.run_steps(1);
        if !harness.state().drum_vst.load.is_running() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let state = &harness.state().drum_vst;
    assert!(!state.load.is_running(), "the load finishes");
    assert!(!state.status.is_empty(), "the failure is reported");
    assert!(state.status_error, "the failure is drawn as an error: {}", state.status);
    assert!(harness.state().app.drum_vst().is_none());
}
