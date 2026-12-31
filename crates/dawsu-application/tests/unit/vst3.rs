use super::*;
use dawsu_test_support::{Scratch, moduleinfo_bundle};
use dawsu_vst3::warnings::no_sound_message;
use std::time::Duration;

fn wait_pick(app: &mut Application, for_: Vst3PickFor) -> Vst3PickDone {
    for _ in 0..500 {
        if let Some(done) = app.poll_vst3_pick(for_) {
            return done;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("pick did not finish");
}

fn kontakt() -> &'static Path {
    if cfg!(windows) { Path::new(r"C:\Program Files\Common Files\VST3\Kontakt 7.vst3") } else { Path::new("/Library/Audio/Plug-Ins/VST3/Kontakt 7.vst3") }
}

fn app_with_status(status: &str) -> Application {
    let mut app = Application::headless();
    app.shell.status = status.into();
    app
}

const KONTAKT_REJECTED: &str = "Kontakt 7 did not accept its saved settings (for a sampler like Kontakt: the loaded library); it plays its default sound.";
const KONTAKT_SILENT: &str = "Kontakt 7 made no sound. Check its license or the loaded kit or library in the plug-in window.";

#[test]
fn assign_free_vst3_filenames_avoids_case_insensitive_and_extension_collisions() {
    let hits = vec![
        Vst3DrumHit { time_ms: 0.0, pitch: 36, volume: 73, name: "Kick".into() },
        Vst3DrumHit { time_ms: 100.0, pitch: 38, volume: 80, name: "Snare".into() },
    ];
    let mut plan = plan_vst3_drum_export(&hits, VelocityExportMode::default());
    let mut taken = BTreeSet::from(["vst-kick-v73.wav".to_string(), "vst-snare-v80.ogg".to_string()]);
    assign_free_vst3_filenames(&mut plan, &mut taken).unwrap();
    assert_eq!(plan.jobs[0].filename, "vst-kick-v73-2.wav");
    assert_eq!(plan.assignments[0].filename, "vst-kick-v73-2.wav");
    assert_eq!(plan.jobs[1].filename, "vst-snare-v80-2.wav");
    assert_eq!(plan.assignments[1].filename, "vst-snare-v80-2.wav");
}

#[test]
fn picking_one_plugin_lists_it_without_a_library_scan_and_caches_it_for_next_start() {
    let scratch = Scratch::new("vst3-single-pick");
    let plugins_dir = scratch.path("elsewhere");
    let bundle = moduleinfo_bundle(&plugins_dir, "Pick Synth");
    let data = scratch.path("data");
    let mut app = Application::headless_with_projects(data.clone());
    app.plugins.vst3 = Vst3Manager::with_search_dirs(vec![scratch.path("empty-library")])
        .with_host_executable(scratch.path("missing-host.exe"))
        .with_blacklist_path(data.join("vst3-blacklist.json"));
    assert!(app.plugins.vst3.scanned_plugins().is_empty());

    app.spawn_vst3_pick(&bundle, Vst3PickFor::DrumKit).unwrap();
    assert!(app.vst3_pick_running(Vst3PickFor::DrumKit).is_some());
    assert!(app.poll_vst3_pick(Vst3PickFor::KeysoundTrack(1)).is_none(), "another picker never takes it");
    let done = wait_pick(&mut app, Vst3PickFor::DrumKit);
    assert_eq!(done.first_instrument().unwrap().name, "Pick Synth");
    assert!(!app.has_active_background_jobs(), "no library scan started");
    assert_eq!(app.plugins.vst3.scanned_plugins().len(), 1);

    let next = Vst3Manager::with_search_dirs(Vec::new()).with_blacklist_path(data.join("vst3-blacklist.json"));
    assert_eq!(next.scanned_plugins().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Pick Synth"]);
}

#[test]
fn a_plugin_picked_for_the_drums_of_another_map_only_joins_the_list() {
    let scratch = Scratch::new("vst3-late-pick");
    let bundle = moduleinfo_bundle(&scratch.path("elsewhere"), "Late Kit");
    let map = scratch.path("next.osu");
    std::fs::write(&map, crate::tests::sample_osu("Hard", &["256,192,1000,1,0,0:0:0:0:"])).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.plugins.vst3 = Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(scratch.path("missing-host.exe"));
    app.spawn_vst3_pick(&bundle, Vst3PickFor::DrumKit).unwrap();
    crate::tests::open(&mut app, map);
    for _ in 0..500 {
        assert!(app.poll_vst3_pick(Vst3PickFor::DrumKit).is_none(), "it would replace the instrument of the map that is open now");
        if app.vst3_pick_running(Vst3PickFor::DrumKit).is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(app.plugins.vst3.scanned_plugins().iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["Late Kit"]);
}

#[test]
fn a_late_plugin_for_the_drums_does_not_come_back_with_the_next_pick() {
    for next in [Vst3PickFor::KeysoundTrack(1), Vst3PickFor::DrumKit] {
        let scratch = Scratch::new("vst3-late-pick-next");
        let late = moduleinfo_bundle(&scratch.path("a"), "Late Kit");
        let chosen = moduleinfo_bundle(&scratch.path("b"), "Next");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.plugins.vst3 = Vst3Manager::with_search_dirs(Vec::new()).with_host_executable(scratch.path("missing-host.exe"));
        let finished = |app: &mut Application, for_| {
            for _ in 0..500 {
                app.plugins.vst3.drain_pick();
                if app.vst3_pick_running(for_).is_none() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("the pick did not finish");
        };
        // It is read while no window takes it, and then another map or instrument comes.
        app.spawn_vst3_pick(&late, Vst3PickFor::DrumKit).unwrap();
        finished(&mut app, Vst3PickFor::DrumKit);
        app.plugins.drum_vst_generation += 1;
        app.spawn_vst3_pick(&chosen, next).unwrap();
        assert_eq!(app.poll_vst3_pick(Vst3PickFor::DrumKit).filter(|done| done.path == late), None, "{next:?}");
        finished(&mut app, next);
        assert_eq!(app.poll_vst3_pick(next).map(|done| done.path), Some(chosen), "{next:?}");
    }
}

#[test]
fn queued_warnings_show_on_the_status_line_after_a_poll() {
    let mut app = app_with_status("Rendered 3 drum samples");
    let queue = app.plugins.vst3.warnings().clone();
    queue.apply_state(Err::<(), _>("rejected"), kontakt());
    let mut silence = SilenceCheck::default();
    silence.note_peak(0.0);
    assert!(silence.finish(Ok::<_, String>(()), kontakt(), &queue).is_ok());
    queue.apply_state(Err::<(), _>("rejected again"), kontakt());
    app.apply_plugin_warnings();
    assert_eq!(app.shell.status, format!("{KONTAKT_REJECTED} {KONTAKT_SILENT}"));
    assert!(queue.take_all().is_empty(), "the poll drained the queue");
}

#[test]
fn an_empty_poll_keeps_the_status_and_the_view_revision() {
    let mut app = app_with_status("Rendered 3 drum samples");
    let revision = app.editor_view.view_revision;
    app.apply_plugin_warnings();
    app.apply_plugin_warnings();
    assert_eq!(app.shell.status, "Rendered 3 drum samples");
    assert_eq!(app.editor_view.view_revision, revision, "an empty poll must not invalidate the UI");
}

#[test]
fn the_done_status_after_a_render_keeps_the_warning_first() {
    let mut app = app_with_status("idle");
    app.plugins.vst3.warnings().push(no_sound_message("Kontakt 7"));
    app.apply_plugin_warnings();
    app.set_status_after_plugin_render("Bounced VST3 drums: staged 3 samples across 9 hits.");
    assert_eq!(app.shell.status, format!("{KONTAKT_SILENT} Bounced VST3 drums: staged 3 samples across 9 hits."));
    app.plugins.vst3.warnings().push(no_sound_message("Kontakt 7"));
    app.set_status_after_plugin_render("Done.");
    assert_eq!(app.shell.status, format!("{KONTAKT_SILENT} Done."));
}

#[test]
fn the_done_status_without_warnings_is_just_the_done_text() {
    let mut app = app_with_status("idle");
    app.plugins.vst3.warnings().push(no_sound_message("Kontakt 7"));
    app.apply_plugin_warnings();
    app.set_status("The user did something else.");
    app.set_status_after_plugin_render("Done.");
    assert_eq!(app.shell.status, "Done.", "a warning no longer on screen is not brought back");
    app.set_status_after_plugin_render("Done again.");
    assert_eq!(app.shell.status, "Done again.");
}
