//! The menu bar (MAP.md W2-3): the Tauri app's menus, row for row (`menus_data.rs`, recorded from
//! `ui/src/lib/commands.js`). A row that names a catalogue command runs it, with its shortcut from
//! the current keymap; a row whose Tauri version opens a JavaScript flow stays off until that flow
//! is ported, and says so.

pub(crate) mod free_plugins;

use crate::menus_data::{MENUS, Row};
use crate::ux_hints::{self, HintContext};
use dawsu_application::Application;
use eframe::egui;

/// What a menu asks of the app beyond running a command.
pub enum Ask {
    OpenMap,
    SwitchDifficulty(std::path::PathBuf),
    Palette,
    PlaybackStart(dawsu_application::presentation::PlaybackStart),
    /// Undo (`true`) or Redo (`false`) routed to the Keysounds piano roll while in Keysounds mode.
    KeysHistory(bool),
    Window(&'static str),
}

/// The menu rows (by id) the native app answers itself (a window, a file pick) instead of running a catalogue command.
pub const WINDOWS: [&str; 38] = [
    "sampleBrowser",
    "separateDrumsAi",
    "attachDrumStem",
    "clearDrumStem",
    "preferences",
    "folders",
    "startScreen",
    "export",
    "exportToOsu",
    "saveProjectAs",
    "quickStart",
    "extendedTour",
    "audioOutput",
    "keysounds",
    "drumMap",
    "openFromOsu",
    "openCrashLogs",
    "helpWiki",
    "helpFaq",
    "helpBugReport",
    "freePlugins",
    "revertOriginal",
    "undoRevert",
    "importMidi",
    "sharedBase",
    "addLane",
    "fit",
    "deleteActiveLane",
    "openKeysoundProject",
    "saveKeysoundsAs",
    "exportMidi",
    "importManiaHitsounds",
    "reloadInOsu",
    "placeSoundSet",
    "saveSoundSet",
    "soundSetPlacement",
    "viewSettings",
    "mapsetOverview",
];

/// The rows that work with no difficulty open (`enabled: "idle"` in Tauri `commands.js`, plus `quickStart`).
const WITHOUT_MAP: [&str; 13] = [
    "preferences",
    "folders",
    "quickStart",
    "extendedTour",
    "openFromOsu",
    "openCrashLogs",
    "helpWiki",
    "helpFaq",
    "helpBugReport",
    "freePlugins",
    "audioOutput",
    "importOsz",
    "shortcuts",
];

/// Rows whose Tauri `enabled` rule is `"document"` (need a map and no running job; stay on in Keysounds mode and mid-stroke).
const DOCUMENT_ROWS: [&str; 13] = [
    "importMidi",
    "importManiaHitsounds",
    "exportOsz",
    "exportMidi",
    "openKeysoundProject",
    "saveKeysoundsAs",
    "reloadInOsu",
    "export",
    "tapRecord",
    "separateDrumsAi",
    "attachDrumStem",
    "keysounds",
    "mapPreview",
];

/// Rows that stay enabled in Keysounds mode under the default `"edit"` rule (Tauri `keysoundsSafe` in `commands.js`).
const KEYSOUNDS_SAFE: [&str; 34] = [
    "sampleBrowser",
    "openFolder",
    "save",
    "saveProjectAs",
    "startScreen",
    "jumpToTime",
    "copyOsuTimestamp",
    "play",
    "stop",
    "goToStart",
    "goToEnd",
    "playbackStart",
    "returnOnStop",
    "follow",
    "cycle",
    "playLocatorRange",
    "speed",
    "muteSong",
    "skinSoundsOnly",
    "difficulty",
    "browser",
    "inspector",
    "volumePanel",
    "laneNames",
    "compactToolbar",
    "songWaveform",
    "objectLines",
    "zoomIn",
    "zoomOut",
    "fit",
    "viewSettings",
    // Bookmarks belong to the song, not to a lane; their keys work in Keysounds too.
    "addBookmark",
    "previousBookmark",
    "nextBookmark",
];

/// Tauri's `PLAYBACK_SPEEDS`.
const SPEEDS: [f64; 6] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5];

/// The state now of a menu row that switches a setting on or off, or `None` for any other row.
pub(crate) fn toggle(app: &Application, id: &str) -> Option<bool> {
    let p = app.preferences();
    Some(match id {
        "defaultHitsoundMode" => app.default_hitsound_mode(),
        "protect" => p.protect_hitnormals,
        "audition" => p.audition,
        "returnOnStop" => p.return_on_stop,
        "follow" => p.follow,
        "muteSong" => p.song_muted,
        // Playback › Skin sounds only: hear the map as players who ignore beatmap hitsounds.
        "skinSoundsOnly" => app.skin_sounds_only(),
        // Always on in Snap mode Objects, where the object lines are the only lines.
        "objectLines" => crate::grid::object_lines_on(app),
        "showSetMerges" => p.show_set_merges,
        "referenceGuide" => match app.guide_choice() {
            dawsu_application::guide::GuideChoice::Off => false,
            dawsu_application::guide::GuideChoice::File(_) => true,
            dawsu_application::guide::GuideChoice::Auto => app.document().is_none_or(|d| d.hs_mode),
        },
        "hsMode" => app.document().is_some_and(|d| d.hs_mode),
        "browser" => p.show_browser,
        "inspector" => p.show_inspector,
        "volumePanel" => p.show_controller,
        "laneNames" => p.lane_names,
        "compactToolbar" => p.compact_toolbar,
        // Playback › Tap record: A–L tap and record lanes 1–9 while armed.
        "tapRecord" => app.tap_recording_armed(),
        _ => return None,
    })
}

pub(crate) fn set_toggle(app: &mut Application, id: &str, on: bool) {
    match id {
        "defaultHitsoundMode" => app.set_default_hitsound_mode(on),
        "protect" => app.set_normal_protection(on),
        "audition" => app.update_preferences(|p| p.audition = on),
        "returnOnStop" => {
            app.update_preferences(|p| p.return_on_stop = on);
            app.save_preferences();
        }
        "follow" => {
            app.update_preferences(|p| p.follow = on);
            app.save_preferences();
        }
        "muteSong" => {
            app.update_preferences(|p| p.song_muted = on);
            app.gains_changed();
        }
        "skinSoundsOnly" => app.set_skin_sounds_only(on),
        // Snap mode Objects forces the lines on: a shortcut toggle there keeps the saved choice.
        "objectLines" if crate::grid::object_lines_forced(app) => {}
        "objectLines" => {
            app.update_preferences(|p| p.object_lines = on);
            app.save_preferences();
        }
        "showSetMerges" => app.set_show_set_merges(on),
        "referenceGuide" => {
            let next = if on {
                if app.document().is_some_and(|d| !d.hs_mode) {
                    app.guide_diffs()
                        .into_iter()
                        .next()
                        .map(|(_, path, _)| dawsu_application::guide::GuideChoice::File(path))
                        .unwrap_or(dawsu_application::guide::GuideChoice::Auto)
                } else {
                    dawsu_application::guide::GuideChoice::Auto
                }
            } else {
                dawsu_application::guide::GuideChoice::Off
            };
            app.set_guide_choice(next);
        }
        "hsMode" => app.set_hs_mode(on),
        "tapRecord" => {
            if on != app.tap_recording_armed()
                && let Err(error) = app.toggle_tap_recording()
            {
                app.set_error(Some(error));
            }
        }
        "browser" => {
            app.update_preferences(|p| p.show_browser = on);
            app.save_preferences();
        }
        "inspector" => {
            app.update_preferences(|p| p.show_inspector = on);
            app.save_preferences();
        }
        "volumePanel" => {
            app.update_preferences(|p| p.show_controller = on);
            app.save_preferences();
        }
        "laneNames" => {
            app.update_preferences(|p| p.lane_names = on);
            app.save_preferences();
        }
        "compactToolbar" => app.set_compact_toolbar(on),
        _ => {}
    }
}

/// View-state checkboxes owned by the native shell rather than `Application::preferences()`.
#[derive(Clone, Copy, Default)]
pub struct Checks {
    pub map_preview: bool,
    pub used_only: bool,
    pub show_waveform: bool,
    pub sound_first: bool,
    pub playback_start: dawsu_application::presentation::PlaybackStart,
    pub rules: Rules,
}

/// What Tauri's `menuRules` (`menus.js`) read to grey out a row: busy/stroke, Keysounds mode, the
/// selection, range, sound-set placement, undo history, the drum stem, the active lane and the revert backups.
#[derive(Clone, Copy, Default, Debug)]
pub struct Rules {
    /// Background job running (`Application::is_busy`).
    pub busy_job: bool,
    /// Background job running or timeline pointer stroke open (`canEditFromMenu` / `idle`).
    pub busy: bool,
    pub keys_mode: bool,
    pub keys_can_undo: bool,
    pub keys_can_redo: bool,
    pub selection: usize,
    pub range: bool,
    pub placement: bool,
    pub history_position: usize,
    pub history_len: usize,
    pub stem_loaded: bool,
    pub active_lane_deletable: bool,
    pub original_snapshot: bool,
    pub undo_revert: bool,
    /// The Overview screen shows: only rows that never edit stay on (plan P3-02b § 8.1 C1).
    pub overview: bool,
    /// A project is open, which has Export to osu!.
    pub project: bool,
    /// A Save could not keep the keysounds, which has Save keysounds as….
    pub keysounds_refused: bool,
}

pub fn enabled(id: &str, has_map: bool, r: &Rules) -> bool {
    if r.overview && !overview_allows(id) {
        return false;
    }
    let busy_any = r.busy || r.busy_job;
    if id == "openMap" || WITHOUT_MAP.contains(&id) {
        return !busy_any;
    }
    if !has_map {
        return false;
    }
    let edit = !busy_any;
    let edit_hits = edit && !r.keys_mode && !r.overview;
    match id {
        "mapsetOverview" => !r.keys_mode,
        "exportToOsu" => !r.busy_job && r.project,
        "cut" | "copy" | "delete" | "duplicate" | "quantize" | "repeat" | "saveSoundSet" => edit_hits && r.selection > 0,
        "editRange" => edit_hits && r.range,
        "soundSetPlacement" => edit_hits && r.placement,
        "undo" => {
            if r.keys_mode {
                !r.busy_job && r.keys_can_undo
            } else {
                edit && r.history_position != 0
            }
        }
        "redo" => {
            if r.keys_mode {
                !r.busy_job && r.keys_can_redo
            } else {
                edit && r.history_position != r.history_len
            }
        }
        "deleteActiveLane" => edit_hits && r.active_lane_deletable,
        "toggleStemMonitor" | "clearDrumStem" => edit && r.stem_loaded,
        "revertOriginal" => edit_hits && r.original_snapshot,
        "undoRevert" => edit_hits && r.undo_revert,
        "sharedBase" => !r.busy_job && !r.keys_mode,
        id if DOCUMENT_ROWS.contains(&id) => !r.busy_job,
        _ => edit && (!r.keys_mode || KEYSOUNDS_SAFE.contains(&id)),
    }
}

/// The only menu rows the Overview screen leaves on (plan P3-02b § 8.1 C1): rows that never
/// change an `.osu` file or the undo history. Every other row is off there, new rows included.
/// Bookmarks save into the `.osu`, so Add bookmark stays off; Save writes only what the editor
/// already changed; Keysounds goes to the editor.
const OVERVIEW_ON: &[&str] = &[
    // File
    "openMap",
    "openFromOsu",
    "importOsz",
    "openFolder",
    "save",
    "saveProjectAs",
    "export",
    "exportToOsu",
    "exportOsz",
    "startScreen",
    "folders",
    "preferences",
    // Edit (navigation / read-only copy)
    "jumpToTime",
    "copyOsuTimestamp",
    // Playback
    "play",
    "stop",
    "goToStart",
    "goToEnd",
    "playbackStart",
    "returnOnStop",
    "follow",
    "speed",
    "muteSong",
    "audioOutput",
    "skinSoundsOnly",
    // Map
    "difficulty",
    "keysounds",
    "previousBookmark",
    "nextBookmark",
    // View
    "inspector",
    "browser",
    "volumePanel",
    "mapPreview",
    "laneNames",
    "compactToolbar",
    "songWaveform",
    "mapsetOverview",
    "soundFirst",
    "objectLines",
    "usedOnly",
    "viewSettings",
    // Help
    "quickStart",
    "extendedTour",
    "shortcuts",
    "helpWiki",
    "helpFaq",
    "helpBugReport",
    "freePlugins",
    "openCrashLogs",
];

/// Whether a menu row may run while the Overview screen shows (the handlers check it too).
pub(crate) fn overview_allows(id: &str) -> bool {
    OVERVIEW_ON.contains(&id)
}

/// Exact width of the top-level menu labels + 14 px gaps so `egui::MenuBar` hugs its content cleanly.
pub fn bar_width(ui: &egui::Ui) -> f32 {
    let labels: f32 =
        MENUS.iter().map(|(title, _)| ui.painter().layout_no_wrap((*title).into(), egui::FontId::proportional(13.0), egui::Color32::WHITE).size().x).sum();
    let gaps = 14.0 * MENUS.len().saturating_sub(1) as f32;
    (labels + gaps + 2.0).ceil()
}

pub fn show(ui: &mut egui::Ui, app: &mut Application, checks: Checks) -> Option<Ask> {
    let mut ask = None;
    for (title, rows) in MENUS {
        crate::controls::submenu(ui, egui::RichText::new(title).size(13.0), |ui| {
            crate::theme::menu(ui);
            let keys: std::collections::HashMap<String, String> =
                app.shortcuts().into_iter().filter_map(|(id, _, keys)| keys.into_iter().next().map(|k| (id.to_string(), k))).collect();
            let has_map = app.document().is_some();
            let diff_label = app.document().and_then(|d| d.path.file_name()).map(|n| n.to_string_lossy().into_owned());
            let hints = HintContext { has_map, diff_label: diff_label.as_deref(), project: app.project_file().is_some(), rules: &checks.rules };
            render_rows(ui, rows, app, checks, &keys, &hints, has_map, &mut ask);
            #[cfg(feature = "beta-helper")]
            if title == "Help" && crate::debug_drawer::test_helper::settings::help_menu(ui, app) {
                ui.close();
            }
            if title == "View" {
                ui.separator();
                // Note colors: fill Hitsounds and Drums notes by volume or by the lane's color.
                crate::controls::submenu(ui, "Note colors", |ui| {
                    crate::theme::menu(ui);
                    if crate::event_color::note_colors_radios(ui, app.data_root()) {
                        ui.close();
                    }
                });
                // The palette runs editor commands, so it is off on the Overview.
                let allow_palette = !checks.rules.overview;
                let resp = crate::controls::add_enabled(ui, allow_palette, egui::Button::new("Command palette…").shortcut_text("Ctrl+K"))
                    .on_disabled_hover_text("Unavailable in Overview. Open a difficulty to run editor commands.");
                if resp.clicked() {
                    ask = Some(Ask::Palette);
                    ui.close();
                }
            }
        });
    }
    ask
}

#[expect(clippy::too_many_arguments, reason = "recursive menu renderer shares per-frame menu lookup context")]
fn render_rows(
    ui: &mut egui::Ui,
    rows: &[Row],
    app: &mut Application,
    checks: Checks,
    keys: &std::collections::HashMap<String, String>,
    hints: &HintContext<'_>,
    has_map: bool,
    ask: &mut Option<Ask>,
) {
    for row in rows {
        match *row {
            Row::Separator => {
                ui.separator();
            }
            // Submenus stay openable even when all children are disabled so mappers can read
            // why each child is currently unavailable on hover.
            Row::Submenu { label, rows } => {
                crate::controls::submenu(ui, label, |ui| {
                    crate::theme::menu(ui);
                    render_rows(ui, rows, app, checks, keys, hints, has_map, ask);
                });
            }
            // A map that is no project is in osu! already.
            Row::Item { id: "exportToOsu", .. } if !checks.rules.project => {}
            Row::Item { id: "saveKeysoundsAs", .. } if !checks.rules.keysounds_refused => {}
            // Open map… is the native file dialog here (keeps its catalogue shortcut text).
            Row::Item { id: "openMap", label, command } => {
                let allow = enabled("openMap", has_map, &checks.rules);
                let shortcut = command.and_then(|c| keys.get(c)).map(String::as_str).unwrap_or("");
                let mut button = egui::Button::new(label);
                if !shortcut.is_empty() {
                    button = button.shortcut_text(shortcut);
                }
                if ux_hints::attach(crate::controls::add_enabled(ui, allow, button), "openMap", allow, hints).clicked() {
                    *ask = Some(Ask::OpenMap);
                    ui.close();
                }
            }
            Row::Item { id, label, command: Some(command) } => {
                let allow = enabled(id, has_map, &checks.rules);
                let shortcut = keys.get(command).map(String::as_str).unwrap_or("");
                let mut button = egui::Button::new(label);
                if !shortcut.is_empty() {
                    button = button.shortcut_text(shortcut);
                }
                if ux_hints::attach(crate::controls::add_enabled(ui, allow, button), id, allow, hints).clicked() {
                    if matches!(id, "importOsz" | "exportOsz" | "shortcuts" | "generate") {
                        *ask = Some(Ask::Window(id));
                    } else if checks.rules.keys_mode && matches!(id, "undo" | "redo") {
                        *ask = Some(Ask::KeysHistory(id == "undo"));
                    } else {
                        crate::input::run_command_with_clipboard(ui.ctx(), app, command);
                    }
                    ui.close();
                }
            }
            Row::Item { id, label, command: None } if WINDOWS.contains(&id) => {
                let allow = enabled(id, has_map, &checks.rules);
                let mut button = egui::Button::new(label);
                if id == "mapsetOverview" {
                    button = button.shortcut_text("F2");
                } else if id == "sampleBrowser" {
                    button = button.shortcut_text(crate::browser::entry_ui::SHORTCUT_TEXT);
                }
                if ux_hints::attach(crate::controls::add_enabled(ui, allow, button), id, allow, hints).clicked() {
                    *ask = Some(Ask::Window(id));
                    ui.close();
                }
            }
            // View › Map preview, Used lanes only, Collapse sample layers, Song waveform and Sound-first.
            Row::Item { id: id @ ("mapPreview" | "usedOnly" | "collapseLayers" | "songWaveform" | "soundFirst"), label, .. } => {
                let allow = enabled(id, has_map, &checks.rules);
                let resp = match id {
                    "mapPreview" => {
                        let mut on = checks.map_preview;
                        crate::controls::add_enabled(ui, allow, egui::Checkbox::new(&mut on, label))
                    }
                    "usedOnly" => {
                        let mut on = checks.used_only;
                        crate::controls::add_enabled(ui, allow, egui::Checkbox::new(&mut on, label))
                    }
                    "songWaveform" => {
                        let mut on = checks.show_waveform;
                        crate::controls::add_enabled(ui, allow, egui::Checkbox::new(&mut on, label))
                    }
                    "soundFirst" => {
                        let mut on = checks.sound_first;
                        crate::controls::add_enabled(ui, allow, egui::Checkbox::new(&mut on, label))
                    }
                    _ => crate::controls::add_enabled(ui, allow, egui::Button::new(label)),
                };
                if ux_hints::attach(resp, id, allow, hints).clicked() {
                    *ask = Some(Ask::Window(id));
                    ui.close();
                }
            }
            Row::Item { id, label, command: None } if toggle(app, id).is_some() => {
                let forced = id == "objectLines" && crate::grid::object_lines_forced(app);
                let allow = enabled(id, has_map, &checks.rules) && !forced;
                let mut on = crate::panel_sizes::compact_visible(ui.ctx(), id).or_else(|| toggle(app, id)).unwrap_or(false);
                let checkbox = crate::controls::add_enabled(ui, allow, egui::Checkbox::new(&mut on, label));
                let row =
                    if forced { checkbox.on_disabled_hover_text(crate::grid::OBJECT_LINES_FORCED_TIP) } else { ux_hints::attach(checkbox, id, allow, hints) };
                if row.clicked() && !crate::panel_sizes::toggle_compact(ui.ctx(), id, Some(row.id)) {
                    set_toggle(app, id, on);
                }
            }
            Row::Item { id: "playbackStart", label, .. } => {
                use dawsu_application::presentation::PlaybackStart;
                let allow = enabled("playbackStart", has_map, &checks.rules);
                let resp = crate::controls::enabled_ui(ui, allow, |ui| {
                    crate::controls::submenu(ui, label, |ui| {
                        crate::theme::menu(ui);
                        for (mode, text) in [
                            (PlaybackStart::Cursor, "Playhead"),
                            (PlaybackStart::Left, "Left locator (L)"),
                            (PlaybackStart::Selection, "Selection start"),
                            (PlaybackStart::SelectionOrLeft, "Selection, else left locator"),
                        ] {
                            if crate::chrome::radio(ui, checks.playback_start == mode, text).clicked() {
                                *ask = Some(Ask::PlaybackStart(mode));
                                ui.close();
                            }
                        }
                    })
                    .response
                })
                .inner;
                ux_hints::attach(resp, "playbackStart", allow, hints);
            }
            Row::Item { id: "speed", label, .. } => {
                let allow = enabled("speed", has_map, &checks.rules);
                let resp = crate::controls::enabled_ui(ui, allow, |ui| {
                    crate::controls::submenu(ui, label, |ui| {
                        crate::theme::menu(ui);
                        let now = app.playback_speed();
                        for speed in SPEEDS {
                            if crate::chrome::radio(ui, now == speed, format!("{}%", (speed * 100.0) as u32)).clicked() {
                                app.set_speed(speed);
                                ui.close();
                            }
                        }
                        crate::status::speed_switches(ui, app, !checks.rules.overview && !checks.rules.keys_mode);
                    })
                    .response
                })
                .inner;
                ux_hints::attach(resp, "speed", allow, hints);
            }
            // Difficulty: the mapset's difficulties, the open one ticked; a pick opens it.
            Row::Item { id: "difficulty", label, .. } => {
                let allow = enabled("difficulty", has_map, &checks.rules);
                let resp = crate::controls::enabled_ui(ui, allow, |ui| {
                    crate::controls::submenu(ui, label, |ui| {
                        crate::theme::menu(ui);
                        let open = app.document().map(|d| d.path.clone());
                        let mut maps = app.document().map(|d| d.difficulties.clone()).unwrap_or_default();
                        maps.sort();
                        for map in maps {
                            let name = map.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                            let version = dawsu_foundation::path::difficulty_range(&name).map_or(name.clone(), |at| name[at.start - 1..].to_string());
                            if crate::chrome::radio(ui, open.as_ref() == Some(&map), version).clicked() {
                                *ask = Some(Ask::SwitchDifficulty(map));
                                ui.close();
                            }
                        }
                    })
                    .response
                })
                .inner;
                ux_hints::attach(resp, "difficulty", allow, hints);
            }
            Row::Item { id: "goToEnd", label, .. } => {
                let allow = enabled("goToEnd", has_map, &checks.rules);
                if ux_hints::attach(crate::controls::add_enabled(ui, allow, egui::Button::new(label)), "goToEnd", allow, hints).clicked() {
                    app.seek(app.duration_ms());
                    ui.close();
                }
            }
            Row::Item { label, command: None, .. } => {
                crate::controls::add_enabled(ui, false, egui::Button::new(label)).on_disabled_hover_text("Not in the native app yet (rust/MAP.md)");
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/menus.rs"]
mod tests;
