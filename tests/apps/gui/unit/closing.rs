use super::*;
use dawsu_test_support::Scratch;
use std::time::{Duration, Instant};

const MAP: &str = "osu file format v14\n\n[General]\nMode: 0\n\n[Metadata]\nTitle: Close Test\nArtist: Tester\nCreator: Mapper\nVersion: Normal\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,0,1,0,0:0:0:0:kick.wav\n";

fn poll_until(app: &mut Application, done: impl Fn(&Application) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done(app) {
        assert!(Instant::now() < deadline, "timed out polling the app");
        app.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// One frame of `guard` with a close request from the window.
fn request_close(ctx: &egui::Context, app: &mut Application, state: &mut Closing) {
    let mut input = egui::RawInput::default();
    input.viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    let update = crate::updater::StagedUpdate::default();
    let mut armed = false;
    let mut output = ctx.run_ui(input, |ui| {
        guard(ui.ctx(), app, state, &update, &mut armed);
    });
    output.textures_delta.clear();
}

/// PL-FINDING-11: a bounce counts as a job that writes files, but `is_busy()` does not count this one.
#[test]
fn close_waits_for_a_running_keysounds_bounce() {
    let scratch = Scratch::new("closing-keysounds-bounce");
    let map = scratch.path("Normal.osu");
    std::fs::write(&map, MAP).unwrap();

    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map);
    poll_until(&mut app, |a| a.document().is_some() && !a.is_busy());
    app.reset_fresh_open_for_tests();
    app.spawn_keysounds_bounce(serde_json::json!({ "kind": "preview_bounce" }), true).expect("the bounce starts");
    assert!(!app.is_busy(), "the bounce is not in is_busy(): the close guard needs its own check");

    // Not polled: the bounce's job slot stays set until the next poll.
    let ctx = egui::Context::default();
    let mut state = Closing::default();
    request_close(&ctx, &mut app, &mut state);
    assert!(!state.allowed, "the window must not close while a bounce runs");
    assert_eq!(app.error(), Some("Wait for the current job to finish."));

    poll_until(&mut app, |a| !a.has_active_background_jobs());
    app.take_keysounds_bounce_result().expect("bounce result").expect("bounced");
    app.set_error(None);
    request_close(&ctx, &mut app, &mut state);
    assert!(state.allowed, "the window closes once the bounce is done");
}

/// [Normal] beside [Hard], just saved with "Also export to my difficulties" on: the Export runs.
fn exporting_after_a_save(scratch: &Scratch) -> (Application, std::path::PathBuf) {
    let map = scratch.path("Song [Normal].osu");
    let other = scratch.path("Song [Hard].osu");
    std::fs::write(&map, MAP.replace("kick.wav", "")).unwrap();
    std::fs::write(&other, MAP.replace("kick.wav", "").replace("Version: Normal", "Version: Hard")).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map);
    poll_until(&mut app, |a| a.document().is_some() && !a.is_busy());
    app.set_export_on_save(true);
    let rows: Vec<usize> = (0..app.document().unwrap().composer.lanes.len()).collect();
    app.select_box(-1.0, 1000.0, &rows, false, None);
    assert!(app.toggle_selection_addition(dawsu_foundation::Hitsound::Clap));
    app.save();
    poll_until(&mut app, |a| !a.is_busy());
    assert!(app.exports_after_save());
    (app, other)
}

/// One frame of `guard` after the Export has ended.
fn frame_after_the_export(ctx: &egui::Context, app: &mut Application, state: &mut Closing) {
    poll_until(app, |a| !a.is_busy() && !a.exports_after_save());
    let (update, mut armed) = (crate::updater::StagedUpdate::default(), false);
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        guard(ui.ctx(), app, state, &update, &mut armed);
    });
    output.textures_delta.clear();
}

/// Closing right after Ctrl+S waits for the Export after that Save, then closes by itself.
#[test]
fn closing_during_the_export_after_a_save_waits_and_loses_nothing() {
    let scratch = Scratch::new("closing-export-on-save");
    let (mut app, other) = exporting_after_a_save(&scratch);
    let ctx = egui::Context::default();
    let mut state = Closing::default();
    request_close(&ctx, &mut app, &mut state);
    assert!(!state.allowed && app.error().is_none(), "it waits without an error: {:?}", app.error());
    frame_after_the_export(&ctx, &mut app, &mut state);
    assert!(state.allowed, "the window closes without a second click");
    let clap = std::fs::read_to_string(&other).unwrap();
    assert!(clap.contains("256,192,0,1,8,"), "after the other difficulty was written: {clap}");

    // A hit drawn during that Export is not saved yet, so closing asks about it.
    let scratch = Scratch::new("closing-newer-edit");
    let (mut app, _) = exporting_after_a_save(&scratch);
    assert!(app.toggle_selection_addition(dawsu_foundation::Hitsound::Whistle));
    let ctx = egui::Context::default();
    let mut state = Closing::default();
    request_close(&ctx, &mut app, &mut state);
    assert!(!state.asking);
    frame_after_the_export(&ctx, &mut app, &mut state);
    assert!(state.asking && !state.allowed && app.error().is_none(), "{:?}", app.error());

    // The window waits for the Export after a Save, and a curve point set meanwhile is not forgotten.
    let ctx = egui::Context::default();
    let scratch = Scratch::new("closing-export-and-curve");
    let (mut app, _) = exporting_after_a_save(&scratch);
    let mut state = Closing::default();
    request_close(&ctx, &mut app, &mut state);
    assert!(!state.allowed && app.error().is_none(), "it waits: {:?}", app.error());
    add_curve_point(&mut app);
    block_curves(&scratch);
    request_close(&ctx, &mut app, &mut state);
    frame_after_the_export(&ctx, &mut app, &mut state);
    assert!(state.asking && !state.allowed && names_the_curves(&state), "allowed: {}, {:?}", state.allowed, state.curves_not_saved);

    // And with the way free in time, it closes by itself.
    let scratch = Scratch::new("closing-export-and-curve-saved");
    let (mut app, _) = exporting_after_a_save(&scratch);
    let mut state = Closing::default();
    request_close(&ctx, &mut app, &mut state);
    add_curve_point(&mut app);
    frame_after_the_export(&ctx, &mut app, &mut state);
    assert!(state.allowed && curve_points_on_disk(&scratch) == 1, "asking: {}, {:?}", state.asking, app.error());
}

/// Closing right after a click on Export waits for the Save after it. When that Save is refused, the
/// window stays and asks, and the hits are still there.
#[test]
fn closing_during_the_save_after_an_export_loses_nothing() {
    for refused in [false, true] {
        let scratch = Scratch::new("closing-save-after-export");
        let map = scratch.path("Song [Normal].osu");
        let text = MAP.replace("kick.wav", "");
        std::fs::write(&map, &text).unwrap();
        std::fs::write(scratch.path("Song [Hard].osu"), text.replace("Version: Normal", "Version: Hard")).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map.clone());
        poll_until(&mut app, |a| a.document().is_some() && !a.is_busy());
        let rows: Vec<usize> = (0..app.document().unwrap().composer.lanes.len()).collect();
        app.select_box(-1.0, 1000.0, &rows, false, None);
        assert!(app.toggle_selection_addition(dawsu_foundation::Hitsound::Clap));
        app.request_export_preview(dawsu_application::ExportOptions { targets: app.export_targets(), ..Default::default() }).unwrap();
        poll_until(&mut app, |a| a.export_status().preview.is_some());
        let id = app.export_status().preview.unwrap().id;
        app.run_export_and_save(id).unwrap();

        let ctx = egui::Context::default();
        let mut state = Closing::default();
        request_close(&ctx, &mut app, &mut state);
        assert!(!state.allowed && !state.asking && app.error().is_none(), "it waits: {:?}", app.error());
        poll_until(&mut app, |a| a.export_status().written.is_some());
        if refused {
            std::fs::write(&map, format!("{text}256,192,500,1,0,0:0:0:0:\n")).unwrap();
        }
        poll_until(&mut app, |a| !a.saves_after_export());
        frame_after_the_export(&ctx, &mut app, &mut state);
        assert_eq!((state.allowed, state.asking), (!refused, refused), "{} {:?}", app.status(), app.error());
        let saved = std::fs::read_to_string(&map).unwrap().contains("256,192,0,1,8,");
        assert!(if refused { app.is_dirty() && app.status().contains("[Normal] is not saved: ") } else { saved }, "{}", app.status());
    }
}

/// Nothing is unsaved, and the Export that the close waited for was refused. Quitting would hide that.
#[test]
fn closing_during_an_export_that_is_refused_stays_open() {
    let scratch = Scratch::new("closing-refused-export");
    let (map, other) = (scratch.path("Song [Normal].osu"), scratch.path("Song [Hard].osu"));
    let text = MAP.replace("kick.wav", "");
    std::fs::write(&map, text.replace("256,192,0,1,0,", "256,192,0,1,8,")).unwrap();
    std::fs::write(&other, text.replace("Version: Normal", "Version: Hard")).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map);
    poll_until(&mut app, |a| a.document().is_some() && !a.is_busy());
    app.request_export_preview(dawsu_application::ExportOptions { targets: app.export_targets(), ..Default::default() }).unwrap();
    poll_until(&mut app, |a| a.export_status().preview.is_some());
    let id = app.export_status().preview.unwrap().id;
    std::fs::write(&other, text.replace("Version: Normal", "Version: Hard\nTags: osu")).unwrap();
    app.run_export_and_save(id).unwrap();
    let ctx = egui::Context::default();
    let mut state = Closing::default();
    request_close(&ctx, &mut app, &mut state);
    assert!(!state.allowed);
    poll_until(&mut app, |a| !a.saves_after_export());
    frame_after_the_export(&ctx, &mut app, &mut state);
    assert!(!state.allowed && !state.asking);
    assert!(app.export_status().write_error.is_some(), "the Export window says why");
    assert!(app.document().is_some());
}

/// What was recorded and is not on its lanes yet is unsaved work, too.
#[test]
fn close_asks_about_a_take_and_a_curve_point_that_no_file_has_yet() {
    let scratch = Scratch::new("closing-take");
    let map = scratch.path("Normal.osu");
    std::fs::write(&map, MAP).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map);
    poll_until(&mut app, |a| a.document().is_some() && !a.is_busy());
    app.toggle_tap_recording().unwrap();
    assert!(app.tap_lane(0));
    assert!(!app.is_dirty());
    let ctx = egui::Context::default();
    let mut state = Closing::default();
    request_close(&ctx, &mut app, &mut state);
    assert!(state.asking && !state.allowed, "{:?}", app.error());
    assert!(app.is_dirty() && app.tap_recorded_count() == 0, "it is on its lane now");

    // In a project, a curve point set right before the X is unsaved work like any other.
    let ctx = egui::Context::default();
    let scratch = Scratch::new("closing-curve-in-a-project");
    let mut app = open_normal(&scratch);
    app.save_project_as(scratch.path("Song.dawsuhs"));
    poll_until(&mut app, |a| a.project_file().is_some() && !a.is_busy() && !a.is_saving_project());
    assert!(!app.would_lose_work(), "all of it is in the file: {}", app.status());
    add_curve_point(&mut app);
    let mut state = Closing::default();
    request_close(&ctx, &mut app, &mut state);
    assert!(state.asking && !state.allowed, "asking: {}, {:?}", state.asking, app.error());
}

fn open_normal(scratch: &Scratch) -> Application {
    let map = scratch.path("Songs/1 Tester - Close Test/Normal.osu");
    std::fs::create_dir_all(map.parent().unwrap()).unwrap();
    std::fs::write(&map, MAP).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.request_open(map);
    poll_until(&mut app, |a| a.document().is_some() && !a.is_busy());
    app.poll();
    app
}

/// Gives the volume curve of the open map a point that no write has seen yet.
fn add_curve_point(app: &mut Application) {
    load_curves(app);
    edit_loaded_curve(app, 1000);
}

fn load_curves(app: &mut Application) {
    use dawsu_application::mapset_overview::{RowStatus, volume_curves::CurveLoad};
    app.request_mapset_overview(true, None);
    poll_until(app, |a| {
        let rows = &a.mapset_overview().rows;
        let ready = !rows.is_empty() && rows.iter().all(|r| r.status == RowStatus::Ready) && a.volume_curves().load_state() == CurveLoad::Ready;
        ready && !a.has_active_background_jobs()
    });
}

fn edit_loaded_curve(app: &mut Application, time_ms: i64) {
    use dawsu_hitsounding::{volume_envelope::CurveKind, volume_group::CurveEdit};
    let map = app.document().unwrap().path.clone();
    assert!(app.volume_curve_edit(&map, CurveEdit::Add { time_ms, volume: 37, curve: CurveKind::Linear }));
}

/// A file sits where the folder of the volume curves should be: they cannot be saved.
fn block_curves(scratch: &Scratch) {
    let projects = scratch.path("data").join("projects");
    if projects.exists() {
        std::fs::remove_dir_all(&projects).unwrap();
    }
    std::fs::write(&projects, b"in the way").unwrap();
}

fn unblock_curves(scratch: &Scratch) {
    std::fs::remove_file(scratch.path("data").join("projects")).unwrap();
}

fn curve_points_on_disk(scratch: &Scratch) -> usize {
    let mut files = std::fs::read_dir(scratch.path("data").join("projects")).unwrap().map(|e| e.unwrap().path());
    let file = files.find(|p| p.file_name().unwrap().to_string_lossy().starts_with("volume-curves-")).expect("the curves are saved");
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    saved["curves"].as_object().unwrap().values().map(|curve| curve["points"].as_array().unwrap().len()).sum()
}

fn names_the_curves(state: &Closing) -> bool {
    state.curves_not_saved.as_ref().is_some_and(|e| e.starts_with("Could not save volume curves: "))
}

fn change_a_hit(app: &mut Application) {
    let rows: Vec<usize> = (0..app.document().unwrap().composer.lanes.len()).collect();
    app.select_box(-1.0, 1000.0, &rows, false, None);
    assert!(app.toggle_selection_addition(dawsu_foundation::Hitsound::Clap));
}

/// Every state a close can meet while no job runs. It goes through only with nothing unsaved, and an X always
/// closes or asks.
#[test]
fn no_close_loses_work_without_an_answer() {
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Curves {
        Saved,
        New,
        Blocked,
    }
    let ctx = egui::Context::default();
    for (curves, hits) in [Curves::Saved, Curves::New, Curves::Blocked].into_iter().flat_map(|c| [(c, false), (c, true)]) {
        let scratch = Scratch::new("closing-table");
        let mut app = open_normal(&scratch);
        let map = app.document().unwrap().path.clone();
        add_curve_point(&mut app);
        app.save_volume_curves_now().unwrap();
        if hits {
            change_a_hit(&mut app);
        }
        if curves == Curves::Blocked {
            block_curves(&scratch);
        }
        let mut points = 1;
        for case in 0..12 {
            let (click, failed) = (case & 1 != 0, case & 2 != 0);
            let (pending, waits) = [(false, false), (true, false), (true, true)][case >> 2];
            if app.document().is_none() {
                // The case before closed it.
                app.request_open(map.clone());
                poll_until(&mut app, |a| a.document().is_some() && !a.is_busy());
                load_curves(&mut app);
            }
            if curves != Curves::Saved {
                points += 1;
                edit_loaded_curve(&mut app, 1000 * points as i64);
            }
            app.set_error(failed.then(|| "The Save before failed.".into()));
            let mut state = Closing { pending_close_after_save: pending, waits_for_export: waits, ..Default::default() };
            if click {
                request_close(&ctx, &mut app, &mut state);
            } else {
                frame_after_the_export(&ctx, &mut app, &mut state);
            }
            let unsaved = hits || curves == Curves::Blocked;
            let (closes, asks) = match (click, pending && !failed) {
                (true, _) => (!unsaved, unsaved),
                // Hits are unsaved after a Save when the mapper cancelled it, which cancels the close as well.
                (false, true) => (!unsaved, unsaved && (waits || !hits)),
                (false, false) => (false, false),
            };
            let at = format!("curves {curves:?}, hits {hits}, click {click}, failed {failed}, pending {pending}, waits {waits}");
            assert_eq!((state.allowed, state.asking), (closes, asks), "{at}");
            if closes {
                assert_eq!(curve_points_on_disk(&scratch), points, "{at}");
            } else {
                assert_eq!(app.error().is_some(), failed, "the message of the Save stays: {at}");
            }
            if asks {
                assert_eq!(names_the_curves(&state), curves == Curves::Blocked, "{at}");
                // A second, impatient click on the X is no answer.
                request_close(&ctx, &mut app, &mut state);
                assert!(state.asking && !state.allowed, "{at}");
            }
        }
    }
}

/// The buttons of the question while a volume curve cannot be saved.
#[test]
fn the_question_names_the_volume_curves_until_they_are_saved_or_given_up() {
    use egui_kittest::kittest::Queryable;
    type Window = (Application, Closing);
    fn close(h: &mut egui_kittest::Harness<'_, Window>) {
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        h.run_steps(3);
    }
    fn press(h: &mut egui_kittest::Harness<'_, Window>, button: &str) {
        h.get_by_label(button).click();
        h.run_steps(3);
    }
    let window = |app| {
        egui_kittest::Harness::builder().with_context_setup(crate::theme::apply).build_ui_state(
            |ui, (app, state): &mut Window| {
                guard(ui.ctx(), app, state, &crate::updater::StagedUpdate::default(), &mut false);
            },
            (app, Closing::default()),
        )
    };
    let (curves, hits) = ("Could not save volume curves: ", "Save or discard the current difficulty before quitting.");
    let scratch = Scratch::new("closing-curve-buttons");
    let mut app = open_normal(&scratch);
    add_curve_point(&mut app);
    block_curves(&scratch);
    let mut h = window(app);
    close(&mut h);
    assert!(h.query_by_label_contains(curves).is_some() && h.query_by_label_contains("Save or discard").is_none());
    press(&mut h, "Save");
    assert!(h.state().1.asking && !h.state().1.allowed, "still not saved");
    press(&mut h, "Cancel");
    assert!(!h.state().1.asking && !h.state().1.allowed);
    close(&mut h);
    assert!(h.state().1.asking && !h.state().1.allowed, "a later close asks again");
    unblock_curves(&scratch);
    let map = scratch.path("Songs/1 Tester - Close Test/Normal.osu");
    let written = std::fs::metadata(&map).unwrap().modified().unwrap();
    press(&mut h, "Save");
    assert!(h.state().1.allowed && curve_points_on_disk(&scratch) == 1);
    assert_eq!(std::fs::metadata(&map).unwrap().modified().unwrap(), written, "the map had nothing to save");

    let scratch = Scratch::new("closing-curve-given-up");
    let mut app = open_normal(&scratch);
    add_curve_point(&mut app);
    change_a_hit(&mut app);
    block_curves(&scratch);
    let mut h = window(app);
    close(&mut h);
    assert!(h.query_by_label_contains(curves).is_some() && h.query_by_label_contains(hits).is_some(), "one question for both");
    press(&mut h, "Quit without saving");
    assert!(h.state().1.allowed);
}
