//! Sound sets (MAP.md W5-1): Place sound set…, Save selection as sound set…, Sound set placement…,
//! and pending library-update prompts, directly over `Application`'s sound-set API.

use dawsu_application::{Application, PlacementView, SaveSetError, SoundSetLibrary, view::SceneSnapshot};
use eframe::egui::{self, RichText};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// What Reset in the placement window does (`reset_sound_set_placement`).
const RESET_TIP: &str = "Put the sounds you edited by hand back as the set placed them (Ctrl+Z undoes this)";

#[derive(Default)]
pub struct SoundSets {
    place_open: bool,
    save_open: bool,
    placement_id: Option<u64>,
    search: String,
    save_name: String,
    error: Option<String>,
    library: Option<SoundSetLibrary>,
    selected_ids: BTreeSet<String>,
    placement: Option<PlacementView>,
    placement_gain_draft: Option<i32>,
}

/// Places one or more `.dawsuset` files at the playhead, returning how many succeeded or the
/// combined error message when none succeeded.
pub(crate) fn place_sound_set_files(app: &mut Application, map_path: &Path, files: &[PathBuf]) -> Result<usize, String> {
    if files.is_empty() {
        return Ok(0);
    }
    let mut placed = 0usize;
    let mut errors = Vec::new();
    for file in files {
        match app.place_sound_set_file(map_path, file) {
            Ok(()) => placed += 1,
            Err(error) => errors.push(error),
        }
    }
    if placed == 0 {
        return Err(errors.into_iter().next().unwrap_or_else(|| "No sound sets were placed.".into()));
    }
    if !errors.is_empty() {
        app.set_status(format!("Placed {placed} of {} sound sets ({} skipped).", files.len(), errors.len()));
    }
    Ok(placed)
}

impl SoundSets {
    pub fn modal(&self) -> bool {
        self.place_open || self.save_open || self.placement_id.is_some()
    }

    pub fn open_place(&mut self, app: &Application) {
        self.place_open = true;
        self.error = None;
        self.selected_ids.clear();
        self.refresh_library(app);
    }

    pub fn open_save(&mut self) {
        self.save_open = true;
        self.error = None;
    }

    pub fn open_placement(&mut self, app: &Application, scene: Option<&SceneSnapshot>) {
        self.error = None;
        let Some(id) = scene.and_then(|s| s.placement) else {
            crate::toasts::show(crate::toasts::Input {
                tone: "info",
                title: "Sound set placement".into(),
                body: "Select hits from a placed sound set first.".into(),
                ..Default::default()
            });
            return;
        };
        match app.sound_set_placement(id) {
            Ok(view) => {
                self.placement_id = Some(id);
                self.placement_gain_draft = None;
                self.placement = Some(view);
            }
            Err(error) => {
                crate::toasts::show(crate::toasts::Input { tone: "error", title: "Sound set placement".into(), body: error, ..Default::default() });
            }
        }
    }

    fn refresh_library(&mut self, app: &Application) {
        match app.sound_set_library() {
            Ok(lib) => {
                self.library = Some(lib);
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }
}

pub fn show(ctx: &egui::Context, app: &mut Application, state: &mut SoundSets) {
    let map = app.document().map(|d| d.path.clone());

    if state.place_open {
        let mut open = true;
        let spec = crate::chrome::ModalSpec::new("place-sound-set", "Place sound set", 480.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                let p = crate::theme::palette();
                ui.horizontal(|ui| {
                    let filter_w = if state.search.is_empty() { 240.0 } else { 212.0 };
                    ui.add(egui::TextEdit::singleline(&mut state.search).hint_text("Filter sound sets…").desired_width(filter_w));
                    if !state.search.is_empty() && ui.small_button("×").on_hover_text("Clear filter").clicked() {
                        state.search.clear();
                    }
                    if crate::chrome::secondary_button(ui, "Refresh", true).clicked() {
                        state.refresh_library(app);
                    }
                    if crate::chrome::secondary_button(ui, "From file…", map.is_some()).on_disabled_hover_text("Open a difficulty first").clicked()
                        && let Some(map_path) = map.as_ref()
                        && let Some(files) = rfd::FileDialog::new().set_title("Place sound set files").add_filter("Sound set", &["dawsuset"]).pick_files()
                        && !files.is_empty()
                    {
                        match place_sound_set_files(app, map_path, &files) {
                            Ok(count) if count > 0 => {
                                crate::toasts::show(crate::toasts::Input {
                                    tone: "success",
                                    title: if count == 1 { "Sound set placed".into() } else { format!("Placed {count} sound sets") },
                                    body: "Press Ctrl+Z to undo.".into(),
                                    ..Default::default()
                                });
                                state.place_open = false;
                            }
                            Ok(_) => {}
                            Err(error) => state.error = Some(error),
                        }
                    }
                });
                if let Some(err) = &state.error {
                    ui.label(RichText::new(err).color(p.error));
                }
                if state.library.as_ref().is_some_and(|l| l.reading) {
                    state.refresh_library(app);
                    if state.library.as_ref().is_some_and(|l| l.reading) {
                        ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    }
                }
                if let Some(lib) = state.library.clone() {
                    if !lib.configured {
                        ui.label(
                            RichText::new("No hitsound library folder configured. Set one in Preferences › Folders, or use From file…").color(p.secondary),
                        );
                    } else {
                        if lib.reading {
                            ui.label(RichText::new("Reading library sets…").color(p.secondary).small());
                        }
                        let q = state.search.trim().to_lowercase();
                        egui::ScrollArea::vertical().id_salt("place-sound-set-list").max_height(300.0).show(ui, |ui| {
                            let mut shown = 0usize;
                            for set in &lib.sets {
                                if !q.is_empty() && !set.name.to_lowercase().contains(&q) {
                                    continue;
                                }
                                shown += 1;
                                ui.horizontal(|ui| {
                                    let can_place = map.is_some() && !set.duplicate && !set.missing;
                                    let place_disabled_tip = if map.is_none() {
                                        "Open a difficulty first"
                                    } else if set.duplicate {
                                        "Duplicate sound set ID"
                                    } else {
                                        "Sound set file is missing"
                                    };
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.add_enabled(can_place, egui::Button::new("Place").small()).on_disabled_hover_text(place_disabled_tip).clicked()
                                            && let Some(map_path) = map.as_ref()
                                        {
                                            match app.place_library_sound_set(map_path, &set.id) {
                                                Ok(()) => {
                                                    crate::toasts::show(crate::toasts::Input {
                                                        tone: "success",
                                                        title: format!("Placed {}", set.name),
                                                        body: "Press Ctrl+Z to undo.".into(),
                                                        ..Default::default()
                                                    });
                                                    state.place_open = false;
                                                }
                                                Err(error) => state.error = Some(error),
                                            }
                                        }
                                        if set.missing {
                                            ui.label(RichText::new("missing file").color(p.error).small());
                                        }
                                        if set.duplicate {
                                            ui.label(RichText::new("duplicate id").color(p.warning).small());
                                        }
                                        if set.in_map {
                                            ui.label(RichText::new("in map").color(p.accent_text()).small());
                                        }
                                        ui.label(RichText::new(format!("{} sounds", set.sounds)).color(p.secondary).small());
                                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                            let mut checked = state.selected_ids.contains(&set.id);
                                            if ui.add_enabled(can_place, egui::Checkbox::without_text(&mut checked)).changed() {
                                                if checked {
                                                    state.selected_ids.insert(set.id.clone());
                                                } else {
                                                    state.selected_ids.remove(&set.id);
                                                }
                                            }
                                            ui.add(egui::Label::new(RichText::new(&set.name).strong()).truncate()).on_hover_text(&set.name);
                                        });
                                    });
                                });
                            }
                            if shown == 0 {
                                ui.label(RichText::new("No matching sound sets.").color(p.secondary));
                            }
                        });
                    }
                }
            });
            let mut close_now = false;
            let mut place_selected = false;
            let selected_count = state.selected_ids.len();
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if selected_count > 0 {
                        let label = format!("Place selected ({selected_count})");
                        if crate::chrome::primary_button(ui, &label, map.is_some() && !app.is_busy()).clicked() {
                            place_selected = true;
                        }
                    }
                    if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                        close_now = true;
                    }
                });
            });
            if place_selected && let Some(map_path) = map.as_ref() {
                let ids: Vec<String> = state.selected_ids.iter().cloned().collect();
                let mut placed = 0usize;
                let mut skipped = 0usize;
                let mut first_err: Option<String> = None;
                for id in &ids {
                    match app.place_library_sound_set(map_path, id) {
                        Ok(()) => placed += 1,
                        Err(error) => {
                            skipped += 1;
                            if first_err.is_none() {
                                first_err = Some(error);
                            }
                        }
                    }
                }
                if placed > 0 {
                    if skipped > 0 {
                        app.set_status(format!("Placed {placed} of {} sound sets ({skipped} skipped).", ids.len()));
                    }
                    crate::toasts::show(crate::toasts::Input {
                        tone: "success",
                        title: if placed == 1 { "Sound set placed".into() } else { format!("Placed {placed} sound sets") },
                        body: "Press Ctrl+Z to undo.".into(),
                        ..Default::default()
                    });
                    state.selected_ids.clear();
                    state.place_open = false;
                } else if let Some(error) = first_err {
                    state.error = Some(error);
                }
            }
            if close_now {
                m.close();
            }
        });
        if !open {
            state.place_open = false;
        }
    }

    if state.save_open {
        let mut open = true;
        let mut enter = false;
        let mut do_save = false;
        let can_save = map.is_some() && !state.save_name.trim().is_empty();
        let spec = crate::chrome::ModalSpec::new("save-sound-set", "Save selection as sound set", 400.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                let p = crate::theme::palette();
                ui.label("Name");
                enter = ui
                    .add(egui::TextEdit::singleline(&mut state.save_name).hint_text("e.g. Heavy Chorus Kick+Snare").desired_width(f32::INFINITY))
                    .lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if let Some(err) = &state.error {
                    ui.label(RichText::new(err).color(p.error));
                }
            });
            let mut close_now = false;
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::primary_button(ui, "Save", can_save)
                        .on_disabled_hover_text(if map.is_none() { "Open a difficulty first" } else { "Enter a name for the sound set" })
                        .clicked()
                    {
                        do_save = true;
                    }
                    if crate::chrome::secondary_button(ui, "Cancel", true).clicked() {
                        close_now = true;
                    }
                });
            });
            if close_now {
                m.close();
            }
        });
        if (do_save || (enter && can_save))
            && let Some(map_path) = map.as_ref()
        {
            let name = state.save_name.trim().to_string();
            match app.save_sound_set_from_selection(map_path, &name) {
                Ok(()) => {
                    crate::toasts::show(crate::toasts::Input { tone: "success", title: format!("Saved sound set \"{name}\""), ..Default::default() });
                    state.save_name.clear();
                    state.save_open = false;
                }
                Err(SaveSetError::NameTaken(msg) | SaveSetError::Refused(msg)) => state.error = Some(msg),
            }
        }
        if !open {
            state.save_open = false;
        }
    }

    if let Some(id) = state.placement_id {
        let mut open = true;
        let mut close_now = false;
        let view_snap = state.placement.clone();
        let spec = crate::chrome::ModalSpec::new("sound-set-placement", "Sound set placement", 420.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                let p = crate::theme::palette();
                if let Some(view) = view_snap.as_ref() {
                    ui.label(RichText::new(view.name.as_deref().unwrap_or(&view.set_id)).strong());
                    ui.label(RichText::new(format!("{} sounds · {} edited", view.sounds, view.edited)).color(p.secondary).small());
                    if let Some(reason) = &view.frozen {
                        ui.label(RichText::new(reason).color(p.warning).small());
                    } else {
                        let mut gain = state.placement_gain_draft.unwrap_or(view.gain);
                        ui.horizontal(|ui| {
                            ui.label("Volume");
                            let resp = ui.add(egui::Slider::new(&mut gain, 5..=100).suffix("%"));
                            if resp.changed() {
                                state.placement_gain_draft = Some(gain);
                            }
                            let commit = resp.drag_stopped()
                                || (resp.lost_focus() && state.placement_gain_draft.is_some())
                                || (resp.changed() && !resp.dragged() && !resp.has_focus());
                            if commit
                                && let Some(next_gain) = state.placement_gain_draft.take()
                                && next_gain != view.gain
                            {
                                match app.set_sound_set_placement_gain(id, next_gain) {
                                    Ok(()) => {
                                        state.error = None;
                                        state.placement = app.sound_set_placement(id).ok();
                                    }
                                    Err(error) => state.error = Some(error),
                                }
                            }
                        });
                    }
                    if let Some(err) = &state.error {
                        ui.label(RichText::new(err).color(p.error));
                    }
                }
            });
            let mut done = false;
            m.footer(|ui| {
                if let Some(view) = view_snap.as_ref() {
                    if view.newer && crate::chrome::primary_button(ui, "Update from library", true).clicked() {
                        match app.update_sound_set(&view.set_id) {
                            Ok(()) => {
                                crate::toasts::show(crate::toasts::Input { tone: "success", title: "Sound set updated".into(), ..Default::default() });
                                state.error = None;
                                state.placement_gain_draft = None;
                                state.placement = app.sound_set_placement(id).ok();
                            }
                            Err(error) => state.error = Some(error),
                        }
                    }
                    if crate::chrome::secondary_button(ui, "Reset", view.edited > 0)
                        .on_hover_text(RESET_TIP)
                        .on_disabled_hover_text("No manual edits to reset")
                        .clicked()
                    {
                        match app.reset_sound_set_placement(id) {
                            Ok(()) => {
                                state.error = None;
                                state.placement_gain_draft = None;
                                state.placement = app.sound_set_placement(id).ok();
                            }
                            Err(error) => state.error = Some(error),
                        }
                    }
                    if crate::chrome::danger_button(ui, "Unlink", false, true).clicked() {
                        match app.unlink_sound_set_placement(id) {
                            Ok(()) => {
                                crate::toasts::show(crate::toasts::Input { tone: "info", title: "Sound set unlinked".into(), ..Default::default() });
                                close_now = true;
                            }
                            Err(error) => state.error = Some(error),
                        }
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                        done = true;
                    }
                });
            });
            if done {
                m.close();
            }
        });
        if !open || close_now {
            state.placement_id = None;
            state.placement = None;
        }
    }

    // Pending sound-set library update prompts from the backend.
    if let Some(prompt) = app.sound_set_prompts().first().cloned() {
        let mut open = true;
        let spec = crate::chrome::ModalSpec::new("sound-set-prompt", "Sound set updated in library", 460.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                ui.label(format!("\"{}\" changed in your hitsound library ({} placements in this map).", prompt.name, prompt.placements));
                if prompt.edited_keep_files > 0 {
                    ui.label(RichText::new(format!("{} hand-edited sounds keep their old files.", prompt.edited_keep_files)).weak().small());
                }
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::primary_button(ui, "Update placements", true).clicked()
                        && let Err(error) = app.answer_sound_set_prompt(&prompt.set_id, true)
                    {
                        crate::toasts::show(crate::toasts::Input { tone: "error", title: "Sound set update failed".into(), body: error, ..Default::default() });
                    }
                    if crate::chrome::secondary_button(ui, "Keep current", true).clicked()
                        && let Err(error) = app.answer_sound_set_prompt(&prompt.set_id, false)
                    {
                        crate::toasts::show(crate::toasts::Input { tone: "error", title: "Sound set prompt failed".into(), body: error, ..Default::default() });
                    }
                });
            });
        });
        if !open {
            let _ = app.answer_sound_set_prompt(&prompt.set_id, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::smoke_tests::{CTRL, build_harness, open_copied_map, replace_focused_text, step_until};
    use dawsu_test_support::Scratch;
    use eframe::egui;
    use egui_kittest::kittest::Queryable;
    use std::fs;
    use std::time::Duration;

    const MAP: &str = "osu file format v14\n\n[General]\nAudioFilename: audio.mp3\nSampleSet: Normal\nMode: 0\n\n[Metadata]\nTitle:Sets\nArtist:dawsu!\nCreator:Tests\nVersion:Sets\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,70,1,0\n\n[HitObjects]\n256,192,1000,1,10,0:0:0:0:\n";

    /// A short 16-bit mono 44.1 kHz PCM `.wav` a sound set can copy from the skin.
    fn wav() -> Vec<u8> {
        let data: Vec<u8> = (0..64).flat_map(|i: i16| ((i % 16) * 1000).to_le_bytes()).collect();
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0\x44\xac\0\0\x88\x58\x01\0\x02\0\x10\0data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        out
    }

    /// R-UX-SHAREDBASE-SETS L8: a step that works clears the last error in the placement window,
    /// and Reset says what it does.
    #[test]
    fn kittest_placement_window_clears_an_old_error_when_reset_works() {
        let scratch = Scratch::new("kittest-sound-set-error");
        let mapset = scratch.path("mapset");
        fs::create_dir_all(&mapset).unwrap();
        let map = mapset.join("dawsu! - Sets (Tests) [Sets].osu");
        fs::write(&map, MAP).unwrap();
        let (skin, library) = (scratch.path("skin"), scratch.path("library"));
        fs::create_dir_all(&skin).unwrap();
        fs::create_dir_all(&library).unwrap();
        for bank in ["normal", "soft", "drum"] {
            for sound in ["hitnormal", "hitwhistle", "hitfinish", "hitclap"] {
                fs::write(skin.join(format!("{bank}-{sound}.wav")), wav()).unwrap();
            }
        }
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, map);
        harness.state_mut().app.update_preferences(|p| {
            p.hitsound_library = Some(library.clone());
            p.default_samples = skin.clone();
        });
        let click = |harness: &mut egui_kittest::Harness<'_, crate::Native>, label: &str| {
            harness.query_all_by_label(label).last().unwrap_or_else(|| panic!("missing {label:?}")).click();
            harness.run_steps(3);
        };

        // Save the selection as a set and place it at 2 s.
        harness.key_press_modifiers(CTRL, egui::Key::A);
        harness.run_steps(2);
        harness.state_mut().sound_sets.open_save();
        harness.run_steps(3);
        harness.query_all_by_role(egui::accesskit::Role::TextInput).last().expect("name field").click();
        harness.run_steps(2);
        replace_focused_text(&mut harness, "Kick and clap");
        click(&mut harness, "Save");
        assert!(!harness.state().sound_sets.modal(), "save closes the window (error: {:?})", harness.state().sound_sets.error);
        {
            let native = harness.state_mut();
            native.sound_sets.open_place(&native.app);
        }
        step_until(&mut harness, Duration::from_secs(5), |n| n.app.sound_set_library().is_ok_and(|l| !l.reading && !l.sets.is_empty()));
        harness.run_steps(3);
        click(&mut harness, "Refresh");
        harness.state_mut().app.seek(2000.0);
        harness.run_steps(2);
        click(&mut harness, "Place");
        step_until(&mut harness, Duration::from_secs(5), |n| !n.app.is_busy() && n.scene.as_ref().is_some_and(|s| s.placement.is_some()));

        // An error from an earlier step goes away once Reset works; Reset is disabled with 0 edits.
        {
            let native = harness.state_mut();
            native.sound_sets.open_placement(&native.app, native.scene.as_ref());
            native.sound_sets.error = Some("An earlier step failed.".into());
        }
        harness.run_steps(3);
        assert!(harness.query_by_label("An earlier step failed.").is_some());
        click(&mut harness, "Reset");
        assert!(harness.query_by_label("An earlier step failed.").is_some(), "Reset is disabled when edited == 0");
        harness.state_mut().sound_sets.placement.as_mut().expect("placement view").edited = 1;
        harness.run_steps(3);
        click(&mut harness, "Reset");
        assert!(harness.query_by_label("An earlier step failed.").is_none(), "Reset worked, so the old error is gone");
        assert_eq!(super::RESET_TIP, "Put the sounds you edited by hand back as the set placed them (Ctrl+Z undoes this)");
    }

    #[test]
    fn place_sound_set_files_handles_empty_and_missing_files() {
        let scratch = dawsu_test_support::Scratch::new("sound-set-multi-files");
        let mut app = dawsu_application::Application::headless_with_projects(scratch.path("data"));
        let map = scratch.path("Missing.osu");
        assert_eq!(super::place_sound_set_files(&mut app, &map, &[]), Ok(0));
        let err = super::place_sound_set_files(&mut app, &map, &[scratch.path("a.dawsuset"), scratch.path("b.dawsuset")]).unwrap_err();
        assert!(!err.is_empty(), "missing map/files must return an error");
    }
}
