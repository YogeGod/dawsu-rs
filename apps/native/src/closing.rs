//! Closing the window: a running job or save holds it open, then unsaved changes ask first;
//! otherwise the session is saved and the document closed before the window goes.

use dawsu_application::Application;
use eframe::egui;

#[derive(Default)]
pub struct Closing {
    /// The unsaved-changes question is showing.
    pub(crate) asking: bool,
    /// The close was answered: let the window go.
    pub(crate) allowed: bool,
    /// User chose "Save" in the quit prompt, or closed right after a Save that also exports; finish
    /// closing once that succeeds.
    pub(crate) pending_close_after_save: bool,
    /// That close waits for the export after a Save. Edits made since get the question.
    waits_for_export: bool,
    /// Why the last look for unsaved work could not save the volume curves. The question says it.
    curves_not_saved: Option<String>,
    /// Where the question was drawn last frame (layout checks).
    pub(crate) dialog_rect: Option<egui::Rect>,
}

impl Closing {
    /// Whether closing now would lose work. The last volume curve changes are written first, because a project
    /// reads them from their file.
    fn finds_unsaved_work(&mut self, app: &mut Application) -> bool {
        self.curves_not_saved = app.save_volume_curves_now().err();
        app.would_lose_work() || self.curves_not_saved.is_some()
    }

    /// Nothing but the volume curves is unsaved.
    fn only_curves(&self, app: &Application) -> bool {
        self.curves_not_saved.is_some() && !app.is_dirty() && !app.take_waits()
    }
}

/// Saves the session while the document is still open, then closes it and saves the preferences.
fn tidy(app: &mut Application) {
    if let Err(error) = app.save_session() {
        app.set_status(format!("Session not saved: {error}"));
    }
    app.cancel_export_preview();
    app.close_document();
    if !app.first_launch() {
        app.save_preferences();
    }
}

/// Holds a close the app is not ready for, and asks about unsaved changes. True while asking.
pub fn guard(ctx: &egui::Context, app: &mut Application, state: &mut Closing, update_state: &crate::updater::StagedUpdate, update_armed: &mut bool) -> bool {
    if state.pending_close_after_save && !state.allowed {
        if app.save_problem_review() || app.save_review_files().is_some() {
            // The Save asks something itself. Cancelling that is no reason for the question here.
            state.waits_for_export = false;
        } else if app.is_busy() || app.has_disk_write_in_flight() {
            // Wait for the async save and any file-writing job to finish.
        } else {
            // What changed while it saved is not in the file yet.
            let unsaved = state.finds_unsaved_work(app);
            state.pending_close_after_save = false;
            if !unsaved && app.error().is_none() {
                tidy(app);
                state.allowed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return false;
            }
            state.asking = (std::mem::take(&mut state.waits_for_export) || state.only_curves(app)) && app.error().is_none();
            if !state.asking {
                // Save failed or was cancelled: stay open and disarm any staged update.
                update_state.clear();
                *update_armed = false;
            }
        }
    }
    if ctx.input(|i| i.viewport().close_requested()) && !state.allowed {
        // A bounce or sound set save still writes files: `is_busy` does not count them.
        if app.exports_after_save() || app.is_saving_project() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            state.pending_close_after_save = true;
            state.waits_for_export = true;
        } else if app.is_busy() || app.has_disk_write_in_flight() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            update_state.clear();
            *update_armed = false;
            app.set_error(Some("Wait for the current job to finish.".into()));
        } else if state.asking || state.finds_unsaved_work(app) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            state.asking = true;
        } else {
            tidy(app);
            state.allowed = true;
        }
    }
    if !state.asking {
        return false;
    }
    let only_curves = state.only_curves(app);
    let what = match app.project_name() {
        Some(project) => format!("Save or discard your changes to {project} before quitting."),
        None if app.has_dirty_beatmap() || app.take_waits() => "Save or discard the current difficulty before quitting.".to_owned(),
        None => "Save or discard unsaved Keysound changes before quitting.".to_owned(),
    } + crate::prompts::recording_waits(app);
    let mut answer = None;
    let spec = crate::chrome::ModalSpec::new("closing", "Quit with unsaved changes?", 460.);
    let mut open = true;
    state.dialog_rect = Some(crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            if !only_curves {
                ui.label(what);
            }
            if let Some(error) = &state.curves_not_saved {
                ui.label(error);
            }
        });
        m.footer(|ui| {
            // Right to left, as the other dialogs: Cancel | Quit without saving | Save.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::chrome::primary_button(ui, "Save", true).clicked() {
                    answer = Some("save");
                }
                if crate::chrome::danger_button(ui, "Quit without saving", false, true).clicked() {
                    answer = Some("discard");
                }
                if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                    answer = Some("cancel");
                }
            });
        });
    }));
    if !open {
        answer = Some("cancel");
    }
    match answer {
        Some("discard") => {
            state.asking = false;
            state.pending_close_after_save = false;
            app.drop_project_work();
            tidy(app);
            state.allowed = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        // Save asks its own questions (review, problems); finish closing once save clears dirty state.
        Some("save") => {
            state.asking = false;
            state.pending_close_after_save = true;
            // A project can change while its file is written. That gets the question again.
            state.waits_for_export = app.project_file().is_some();
            app.clear_error();
            // The close writes the volume curves by itself.
            if !only_curves {
                app.save();
            }
        }
        Some(_) => {
            state.asking = false;
            state.pending_close_after_save = false;
            update_state.clear();
            *update_armed = false;
        }
        None => {}
    }
    state.asking
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;
    use std::time::{Duration, Instant};

    const MAP: &str = "osu file format v14\n\n[General]\nMode: 0\n\n[Metadata]\nTitle: Close Test\nArtist: Tester\nCreator: Mapper\nVersion: Normal\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,0,1,0,0:0:0:0:kick.wav\n";

    /// A 2-frame stereo 16-bit WAV.
    fn tiny_wav() -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&44u32.to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&44_100u32.to_le_bytes());
        v.extend_from_slice(&(44_100u32 * 4).to_le_bytes());
        v.extend_from_slice(&4u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&8u32.to_le_bytes());
        for s in [8_000i16, 8_000, -8_000, -8_000] {
            v.extend_from_slice(&s.to_le_bytes());
        }
        v
    }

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

    /// PL-FINDING-11: a sound set save writes files, but `is_busy()` does not count it.
    #[test]
    fn close_waits_for_a_running_sound_set_save() {
        let scratch = Scratch::new("closing-sound-set-save");
        let library = scratch.path("library");
        std::fs::create_dir_all(&library).unwrap();
        std::fs::write(scratch.path("kick.wav"), tiny_wav()).unwrap();
        let map = scratch.path("Normal.osu");
        std::fs::write(&map, MAP).unwrap();

        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.request_open(map);
        poll_until(&mut app, |a| a.document().is_some() && !a.is_busy());
        app.reset_fresh_open_for_tests();
        app.update_preferences(|p| p.hitsound_library = Some(library.clone()));
        let map = app.document().unwrap().path.clone();
        let rows: Vec<usize> = (0..app.document().unwrap().composer.lanes.len()).collect();
        app.select_box(-1.0, 1000.0, &rows, false, None);
        app.spawn_save_sound_set_from_selection(map, "KickSet".into()).expect("save starts");
        assert!(!app.is_busy(), "the save is not in is_busy(): the close guard needs its own check");

        // Not polled: the save's job slot stays set until the next poll.
        let ctx = egui::Context::default();
        let mut state = Closing::default();
        request_close(&ctx, &mut app, &mut state);
        assert!(!state.allowed, "the window must not close while a saved hit save writes files");
        assert_eq!(app.error(), Some("Wait for the current job to finish."));

        poll_until(&mut app, |a| !a.has_active_background_jobs());
        app.take_save_sound_set_result().expect("save result").expect("saved");
        app.set_error(None);
        request_close(&ctx, &mut app, &mut state);
        assert!(state.allowed, "the window closes once the save is done");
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
    fn close_waits_for_the_export_after_a_save() {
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
    }

    /// A hit drawn during that Export is not saved yet, so closing asks about it.
    #[test]
    fn close_asks_about_edits_newer_than_the_exported_save() {
        let scratch = Scratch::new("closing-newer-edit");
        let (mut app, _) = exporting_after_a_save(&scratch);
        assert!(app.toggle_selection_addition(dawsu_foundation::Hitsound::Whistle));
        let ctx = egui::Context::default();
        let mut state = Closing::default();
        request_close(&ctx, &mut app, &mut state);
        assert!(!state.asking);
        frame_after_the_export(&ctx, &mut app, &mut state);
        assert!(state.asking && !state.allowed && app.error().is_none(), "{:?}", app.error());
    }

    /// What was recorded and is not on its lanes yet is unsaved work, too.
    #[test]
    fn close_asks_about_a_take_that_is_not_placed_yet() {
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

    /// The window waits for the Export after a Save, and a curve point set meanwhile is not forgotten.
    #[test]
    fn close_after_an_export_asks_about_a_new_curve_point_that_cannot_be_saved() {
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

    /// In a project, a curve point set right before the X is unsaved work like any other.
    #[test]
    fn close_asks_about_a_curve_point_that_the_project_file_lacks() {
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
}
