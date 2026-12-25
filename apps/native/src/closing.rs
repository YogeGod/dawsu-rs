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
    /// The window stayed because the volume curves could not be saved. The next close goes through.
    curves_not_saved: bool,
    /// Where the question was drawn last frame (layout checks).
    pub(crate) dialog_rect: Option<egui::Rect>,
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

const CLOSE_AGAIN: &str = "Close dawsu! again to quit without your last volume curve changes.";

/// Writes the volume curves that are not on disk yet. False when that fails: the window stays open and says why. Only
/// once (`told`), so the next close goes through.
fn curves_are_safe(app: &mut Application, told: &mut bool) -> bool {
    match app.save_volume_curves_now() {
        Ok(()) => *told = false,
        Err(_) if *told => {}
        Err(error) => {
            *told = true;
            app.set_error(Some(format!("{error} {CLOSE_AGAIN}")));
            return false;
        }
    }
    // This close answers the warning. Left on the screen, it would hold the window open after a Save or an Export.
    if app.error().is_some_and(|error| error.ends_with(CLOSE_AGAIN)) {
        app.clear_error();
    }
    true
}

/// Holds a close the app is not ready for, and asks about unsaved changes. True while asking.
pub fn guard(ctx: &egui::Context, app: &mut Application, state: &mut Closing, update_state: &crate::updater::StagedUpdate, update_armed: &mut bool) -> bool {
    // Once the curves are saved after all, a later failure is told again.
    state.curves_not_saved &= app.volume_curves().is_dirty();
    if state.pending_close_after_save && !state.allowed {
        if app.save_problem_review() || app.save_review_files().is_some() {
            // The Save asks something itself. Cancelling that is no reason for the question here.
            state.waits_for_export = false;
        } else if app.is_busy() || app.has_disk_write_in_flight() {
            // Wait for the async save and any file-writing job to finish.
        } else {
            // What changed while it saved is not in the file yet. A project counts the curves, so they come first.
            let curves = curves_are_safe(app, &mut state.curves_not_saved);
            let unsaved = app.would_lose_work();
            state.pending_close_after_save = false;
            if curves && !unsaved && app.error().is_none() {
                tidy(app);
                state.allowed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return false;
            }
            state.asking = std::mem::take(&mut state.waits_for_export) && app.error().is_none();
            if !state.asking {
                // Save failed or was cancelled: stay open and disarm any staged update.
                update_state.clear();
                *update_armed = false;
            }
        }
    }
    if ctx.input(|i| i.viewport().close_requested()) && !state.allowed {
        let curves = curves_are_safe(app, &mut state.curves_not_saved);
        let unsaved = !app.is_busy() && app.would_lose_work();
        if !curves {
            // The message asks for another click. A close that already waits must not answer it.
            state.pending_close_after_save = false;
            state.waits_for_export = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            update_state.clear();
            *update_armed = false;
        } else if app.exports_after_save() || app.is_saving_project() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            state.pending_close_after_save = true;
            state.waits_for_export = true;
        } else if app.is_busy() || app.has_disk_write_in_flight() {
            // A bounce or sound set save still writes files: `is_busy` does not count them.
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            update_state.clear();
            *update_armed = false;
            app.set_error(Some("Wait for the current job to finish.".into()));
        } else if unsaved {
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
            ui.label(what);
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
            app.save();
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
        use dawsu_application::mapset_overview::{RowStatus, volume_curves::CurveLoad};
        app.request_mapset_overview(true, None);
        poll_until(app, |a| {
            let rows = &a.mapset_overview().rows;
            let ready = !rows.is_empty() && rows.iter().all(|r| r.status == RowStatus::Ready) && a.volume_curves().load_state() == CurveLoad::Ready;
            ready && !a.has_active_background_jobs()
        });
        edit_loaded_curve(app, 1000);
    }

    fn edit_loaded_curve(app: &mut Application, time_ms: i64) {
        use dawsu_hitsounding::{volume_envelope::CurveKind, volume_group::CurveEdit};
        let map = app.document().unwrap().path.clone();
        assert!(app.volume_curve_edit(&map, CurveEdit::Add { time_ms, volume: 37, curve: CurveKind::Linear }));
    }

    /// The last change of a volume curve is in its file before the window goes, or the mapper is told.
    #[test]
    fn close_saves_the_volume_curves_or_says_why_not() {
        let ctx = egui::Context::default();
        let scratch = Scratch::new("closing-curves-blocked");
        let mut app = open_normal(&scratch);
        add_curve_point(&mut app);
        // A file sits where the folder of the curves should be.
        let projects = scratch.path("data").join("projects");
        if projects.exists() {
            std::fs::remove_dir_all(&projects).unwrap();
        }
        std::fs::write(&projects, b"in the way").unwrap();
        let mut state = Closing::default();
        request_close(&ctx, &mut app, &mut state);
        assert!(!state.allowed && !state.asking, "the window stays while the curves are not saved");
        let error = app.error().unwrap_or_default();
        assert!(error.starts_with("Could not save volume curves: "), "{error}");
        assert!(error.ends_with(" Close dawsu! again to quit without your last volume curve changes."), "{error}");
        request_close(&ctx, &mut app, &mut state);
        assert!(state.allowed, "the second close goes through");

        let scratch = Scratch::new("closing-curves-saved");
        let mut app = open_normal(&scratch);
        add_curve_point(&mut app);
        let mut state = Closing::default();
        request_close(&ctx, &mut app, &mut state);
        assert!(state.allowed && app.error().is_none(), "{:?}", app.error());
        let mut files = std::fs::read_dir(scratch.path("data").join("projects")).unwrap().map(|e| e.unwrap().path());
        let curves = files.find(|p| p.file_name().unwrap().to_string_lossy().starts_with("volume-curves-")).expect("the curves are saved");
        let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(curves).unwrap()).unwrap();
        assert_eq!(saved["curves"]["normal.osu"]["points"][0]["volume"], 37);
    }

    /// With unsaved hits as well, the curves are named first. The question about the hits comes at the next close.
    #[test]
    fn close_names_the_curves_before_it_asks_about_unsaved_hits() {
        let ctx = egui::Context::default();
        let scratch = Scratch::new("closing-curves-and-hits");
        let mut app = open_normal(&scratch);
        add_curve_point(&mut app);
        let rows: Vec<usize> = (0..app.document().unwrap().composer.lanes.len()).collect();
        app.select_box(-1.0, 1000.0, &rows, false, None);
        assert!(app.toggle_selection_addition(dawsu_foundation::Hitsound::Clap));
        let projects = scratch.path("data").join("projects");
        if projects.exists() {
            std::fs::remove_dir_all(&projects).unwrap();
        }
        std::fs::write(&projects, b"in the way").unwrap();
        let mut state = Closing::default();
        request_close(&ctx, &mut app, &mut state);
        let error = app.error().unwrap_or_default();
        assert!(!state.asking && error.starts_with("Could not save volume curves: "), "asking: {}, {error}", state.asking);
        request_close(&ctx, &mut app, &mut state);
        assert!(state.asking && !state.allowed && app.error().is_none(), "then the question about the hits alone: {:?}", app.error());
    }

    /// The window waits for the Export after a Save, and a curve point set meanwhile is not forgotten.
    #[test]
    fn close_after_an_export_names_a_new_curve_point_that_cannot_be_saved() {
        let ctx = egui::Context::default();
        let scratch = Scratch::new("closing-export-and-curve");
        let (mut app, _) = exporting_after_a_save(&scratch);
        let mut state = Closing::default();
        request_close(&ctx, &mut app, &mut state);
        assert!(!state.allowed && app.error().is_none(), "it waits: {:?}", app.error());
        add_curve_point(&mut app);
        let projects = scratch.path("data").join("projects");
        std::fs::remove_dir_all(&projects).unwrap();
        std::fs::write(&projects, b"in the way").unwrap();
        frame_after_the_export(&ctx, &mut app, &mut state);
        let error = app.error().unwrap_or_default();
        assert!(!state.allowed && error.starts_with("Could not save volume curves: "), "allowed: {}, {error}", state.allowed);
        request_close(&ctx, &mut app, &mut state);
        assert!(state.allowed, "the second close goes through");
    }

    /// As `exporting_after_a_save`, with the volume curves loaded and their file on disk.
    fn exporting_with_curves(scratch: &Scratch) -> (Application, std::path::PathBuf) {
        let (mut app, _) = exporting_after_a_save(scratch);
        poll_until(&mut app, |a| !a.is_busy() && !a.exports_after_save());
        add_curve_point(&mut app);
        app.save_volume_curves_now().unwrap();
        let mut files = std::fs::read_dir(scratch.path("data").join("projects")).unwrap().map(|e| e.unwrap().path());
        let curves = files.find(|p| p.file_name().unwrap().to_string_lossy().starts_with("volume-curves-")).unwrap();
        assert!(app.toggle_selection_addition(dawsu_foundation::Hitsound::Whistle));
        app.save();
        poll_until(&mut app, |a| !a.is_busy());
        assert!(app.exports_after_save());
        (app, curves)
    }

    /// A write over a read-only file fails.
    fn read_only(file: &std::path::Path, on: bool) {
        let mut rights = std::fs::metadata(file).unwrap().permissions();
        rights.set_readonly(on);
        std::fs::set_permissions(file, rights).unwrap();
    }

    fn warned(app: &Application) -> bool {
        app.error().is_some_and(|e| e.starts_with("Could not save volume curves: ") && e.ends_with("without your last volume curve changes."))
    }

    /// The second close after that message waits for a running Export as usual, and needs no third one.
    #[test]
    fn close_again_while_an_export_runs_closes_when_it_is_done() {
        let ctx = egui::Context::default();
        let scratch = Scratch::new("closing-again-during-export");
        let (mut app, curves) = exporting_with_curves(&scratch);
        let mut state = Closing::default();
        edit_loaded_curve(&mut app, 2000);
        read_only(&curves, true);
        request_close(&ctx, &mut app, &mut state);
        read_only(&curves, false);
        assert!(!state.allowed && warned(&app), "{:?}", app.error());
        request_close(&ctx, &mut app, &mut state);
        assert!(!state.allowed, "it waits for the Export");
        frame_after_the_export(&ctx, &mut app, &mut state);
        assert!(state.allowed, "{:?}", app.error());
    }

    /// A close that waits for the Export already does not answer the message by itself.
    #[test]
    fn a_waiting_close_stays_open_after_the_message_about_the_curves() {
        let ctx = egui::Context::default();
        let scratch = Scratch::new("closing-waits-then-warns");
        let (mut app, curves) = exporting_with_curves(&scratch);
        let mut state = Closing::default();
        request_close(&ctx, &mut app, &mut state);
        assert!(!state.allowed && app.error().is_none(), "it waits for the Export: {:?}", app.error());
        edit_loaded_curve(&mut app, 2000);
        read_only(&curves, true);
        request_close(&ctx, &mut app, &mut state);
        assert!(!state.allowed && warned(&app), "{:?}", app.error());
        frame_after_the_export(&ctx, &mut app, &mut state);
        read_only(&curves, false);
        assert!(!state.allowed && warned(&app), "nobody clicked X again: allowed {}, {:?}", state.allowed, app.error());
    }

    /// Once a close has saved the curves, a later point that cannot be saved is named again.
    #[test]
    fn a_waiting_close_names_a_later_curve_point_again() {
        let ctx = egui::Context::default();
        let scratch = Scratch::new("closing-warns-again");
        let (mut app, curves) = exporting_with_curves(&scratch);
        let mut state = Closing { curves_not_saved: true, ..Default::default() };
        edit_loaded_curve(&mut app, 2000);
        request_close(&ctx, &mut app, &mut state);
        assert!(!state.allowed && !app.volume_curves().is_dirty(), "this one saves the point and waits for the Export");
        poll_until(&mut app, |a| !a.is_busy() && !a.exports_after_save());
        edit_loaded_curve(&mut app, 3000);
        read_only(&curves, true);
        frame_after_the_export(&ctx, &mut app, &mut state);
        read_only(&curves, false);
        assert!(!state.allowed && warned(&app), "allowed {}, {:?}", state.allowed, app.error());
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
