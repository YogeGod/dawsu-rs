use super::{SCALES, caption, open_folder, pick_preset};
use dawsu_application::Application;
use dawsu_application::folders::Folder;
use eframe::egui::{self, RichText};

const AUTOSAVE: [(u32, &str); 5] = [(0, "Off"), (15, "15s"), (30, "30s (default)"), (60, "60s"), (120, "120s")];

fn pick_songs(app: &mut Application) {
    if app.first_launch() {
        app.set_error(Some("Choose a keyboard preset first.".into()));
    } else if let Some(folder) = rfd::FileDialog::new().set_title("osu! Songs folder").pick_folder() {
        app.update_preferences(|p| p.songs_folder = folder);
        app.save_preferences();
    }
}

fn pick_library(app: &mut Application) {
    if let Some(folder) = rfd::FileDialog::new().set_title("Hitsound library").pick_folder() {
        app.update_preferences(|p| p.hitsound_library = Some(folder));
        app.save_preferences();
    }
}

fn path_row(ui: &mut egui::Ui, shown: &str, button: &str) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        let mut text = shown.to_string();
        ui.add(egui::TextEdit::singleline(&mut text).interactive(false).desired_width(360.0));
        clicked = ui.button(button).clicked();
    });
    clicked
}

pub(super) fn this_map(ui: &mut egui::Ui, app: &mut Application) {
    ui.label(RichText::new("This map").strong());
    caption(ui, &app.document().map(|d| dawsu_foundation::display_path(&d.path)).unwrap_or_default());
    ui.horizontal(|ui| {
        ui.label("Song offset (ms)");
        let mut offset = app.song_offset();
        if ui.add(egui::DragValue::new(&mut offset).range(-60000.0..=60000.0).speed(1.0)).changed() {
            app.set_song_offset(offset);
        }
    });
    let mut hs = app.document().is_some_and(|d| d.hs_mode);
    if crate::chrome::switch_row(ui, &mut hs, "Hitsounding mode (show drawn hits as live circles)", true).changed() {
        app.set_hs_mode(hs);
    }
    ui.separator();
    ui.label(RichText::new("Mapset folders").strong());
    ui.horizontal(|ui| {
        if ui.button("Open map folder").clicked() {
            open_folder(app, Folder::Map);
        }
        if ui.button("Open project folder").clicked() {
            open_folder(app, Folder::Project);
        }
    });
}

pub(super) fn general(ui: &mut egui::Ui, app: &mut Application) {
    ui.horizontal(|ui| {
        ui.label(RichText::new("Interface scale").strong());
        ui.add_space(8.0);
        caption(ui, "Ctrl + = / Ctrl + -, Ctrl + 0 resets");
    });
    let now = (ui.ctx().zoom_factor() * 100.0).round() as u32;
    let names = SCALES.map(|pct| format!("{pct}%"));
    let choices: Vec<_> = SCALES.iter().zip(&names).map(|(&pct, name)| crate::controls::Choice::new(pct, name, now == pct)).collect();
    if let Some(pct) = crate::controls::Pick::ROW.wrapped().show(ui, &choices) {
        ui.ctx().set_zoom_factor(pct as f32 / 100.0);
    }
    ui.separator();
    ui.label(RichText::new("Controls").strong());
    let mut osu = app.preferences().key_preset == "osu!";
    if crate::chrome::segmented_tabs(ui, &mut osu, &[(true, "osu! editor controls", true), (false, "DAW-like keys", true)]) {
        pick_preset(app, if osu { "osu!" } else { "DAW" });
    }
    caption(
        ui,
        if osu {
            "Wheel scrolls time, Alt+wheel zooms, osu! editor shortcuts active."
        } else {
            "Wheel scrolls the lanes, Ctrl+wheel zooms in time, 1-4 pick tools."
        },
    );
    ui.separator();
    ui.label(RichText::new("osu! Songs folder").strong());
    caption(ui, "Used to browse mapsets and resolve default hitsounds.");
    let songs = dawsu_foundation::display_path(&app.preferences().songs_folder);
    if path_row(ui, if songs.is_empty() { "Not configured" } else { &songs }, "Change…") {
        pick_songs(app);
    }
    ui.label(RichText::new("Sample library folder").strong());
    let library = app.preferences().hitsound_library.as_ref().map(dawsu_foundation::display_path);
    if path_row(ui, library.as_deref().unwrap_or("No library folder selected"), "Add folder…") {
        pick_library(app);
    }
    ui.separator();
    ui.label(RichText::new("Save & Export").strong());
    let mut clean = app.preferences().clean_redundant_greenlines;
    if crate::chrome::switch_row(ui, &mut clean, "Clean redundant greenlines on Save & Export", true).changed() {
        app.update_preferences(|p| p.clean_redundant_greenlines = clean);
        app.save_preferences();
    }
    caption(
        ui,
        "Removes extra green timing lines that don't change sample set, volume, slider velocity, or kiai. Off by default so untouched .osu lines stay identical.",
    );
    let mut reload = app.preferences().reload_osu_after_save;
    if crate::chrome::switch_row(ui, &mut reload, "Remind me to reload osu! after Save", true).changed() {
        app.set_reload_osu_after_save(reload);
    }
    caption(ui, "Shows a reminder after saving. Reload manually in osu!stable with Ctrl+L only after checking for unsaved changes.");
    let mut top = app.preferences().vst3_always_on_top;
    if crate::chrome::switch_row(ui, &mut top, "Keep plugin windows always on top", true).changed() {
        app.set_vst3_always_on_top(top);
    }
    caption(ui, "Off by default so VST3 plugin windows lower cleanly when you Alt+Tab to osu!.");
    let secs = app.preferences().autosave_interval_secs;
    ui.horizontal(|ui| {
        ui.label("Recovery copy interval");
        let shown = AUTOSAVE.iter().find(|a| a.0 == secs).map_or_else(|| format!("{secs}s"), |a| a.1.to_string());
        crate::controls::combo("pref-autosave").selected_text(shown).show_ui(ui, |ui| {
            for (value, label) in AUTOSAVE {
                if ui.selectable_label(secs == value, label).clicked() {
                    app.set_autosave_interval_secs(value);
                }
            }
        });
    });
    caption(ui, "While a difficulty has unsaved hits or keysounds, dawsu! keeps a recovery copy this often. After a crash, the start screen offers it.");
    #[cfg(feature = "beta-helper")]
    crate::debug_drawer::test_helper::settings::section(ui, app);
}

pub(super) fn folders(ui: &mut egui::Ui, app: &mut Application) {
    ui.label(RichText::new("Songs folder").strong());
    let songs = dawsu_foundation::display_path(&app.preferences().songs_folder);
    if path_row(ui, if songs.is_empty() { "Not configured" } else { &songs }, "Choose…") {
        pick_songs(app);
    }
    ui.label(RichText::new("Hitsound library").strong());
    let library = app.preferences().hitsound_library.as_ref().map(dawsu_foundation::display_path);
    ui.horizontal(|ui| {
        if path_row(ui, library.as_deref().unwrap_or("Not configured"), "Choose…") {
            pick_library(app);
        }
        if library.is_some() && ui.button("Open").clicked() {
            open_folder(app, Folder::Library);
        }
    });
    if app.document().is_some() {
        ui.separator();
        ui.label(RichText::new("Current mapset").strong());
        ui.horizontal(|ui| {
            if ui.button("Open map folder").clicked() {
                open_folder(app, Folder::Map);
            }
            if ui.button("Open project folder").clicked() {
                open_folder(app, Folder::Project);
            }
        });
    }
}

pub(super) fn editor_view(ui: &mut egui::Ui, app: &mut Application) {
    ui.label(RichText::new("Panels and overlays").strong());
    let mut lane_names = app.preferences().lane_names;
    if crate::chrome::switch_row(ui, &mut lane_names, "Show lane names", true).changed() {
        app.update_preferences(|p| p.lane_names = lane_names);
        app.save_preferences();
    }
    // Snap mode Objects: the object lines are always on, so the switch shows on, grayed out.
    let forced = crate::grid::object_lines_forced(app);
    let mut object_lines = app.preferences().object_lines || forced;
    let mut row = crate::chrome::switch_row(ui, &mut object_lines, "Show object lines", !forced);
    if forced {
        row = row.on_disabled_hover_text(crate::grid::OBJECT_LINES_FORCED_TIP);
    }
    if row.changed() {
        app.update_preferences(|p| p.object_lines = object_lines);
        app.save_preferences();
    }
    let mut show_set_merges = app.preferences().show_set_merges;
    if crate::chrome::switch_row(ui, &mut show_set_merges, "Show sample set merges", true).changed() {
        app.set_show_set_merges(show_set_merges);
    }
    let mut reduced_motion = app.preferences().reduced_motion;
    if crate::chrome::switch_row(ui, &mut reduced_motion, "Reduce motion (keep Return-to-Playback anchor steady)", true).changed() {
        app.update_preferences(|p| p.reduced_motion = reduced_motion);
        app.save_preferences();
    }
    ui.horizontal(|ui| {
        ui.label("Note colors");
        crate::event_color::note_colors_radios(ui, app.data_root());
    });
    ui.separator();
    ui.label(RichText::new("Panels").strong());
    let mut show_browser = app.preferences().show_browser;
    if crate::chrome::switch_row(ui, &mut show_browser, "Show Side Panel", true).changed() {
        app.update_preferences(|p| p.show_browser = show_browser);
        app.save_preferences();
    }
    let mut show_inspector = app.preferences().show_inspector;
    if crate::chrome::switch_row(ui, &mut show_inspector, "Show Left Inspector panel", true).changed() {
        app.update_preferences(|p| p.show_inspector = show_inspector);
        app.save_preferences();
    }
    let mut show_controller = app.preferences().show_controller;
    if crate::chrome::switch_row(ui, &mut show_controller, "Show Volume and Mixer panel", true).changed() {
        app.update_preferences(|p| p.show_controller = show_controller);
        app.save_preferences();
    }
    let mut in_overview = app.preferences().open_mapset_in_overview;
    if crate::chrome::switch_row(ui, &mut in_overview, "Open new mapsets in the Overview", true).changed() {
        app.update_preferences(|p| p.open_mapset_in_overview = in_overview);
        app.save_preferences();
    }
}
