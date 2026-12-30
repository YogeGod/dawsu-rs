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
pub const WINDOWS: [&str; 40] = [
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
    "copyHitsounds",
    "importMidi",
    "sharedBase",
    "addLane",
    "fit",
    "deleteActiveLane",
    "openKeysoundProject",
    "saveKeysoundProject",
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
const DOCUMENT_ROWS: [&str; 14] = [
    "importMidi",
    "importManiaHitsounds",
    "exportOsz",
    "exportMidi",
    "openKeysoundProject",
    "saveKeysoundProject",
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
mod tests {
    use super::*;
    use crate::menus_data::HOVER;
    use dawsu_test_support::Scratch;

    /// Every command a menu row names is in the editor's catalogue, as the Tauri app's own test
    /// checks commands.js (`the_menu_command_list_matches_the_command_catalogue`).
    #[test]
    fn every_menu_command_is_in_the_catalogue() {
        let scratch = Scratch::new("native-menus");
        let app = Application::with_data_root(scratch.path("data"));
        let catalogue: Vec<String> = app.shortcuts().into_iter().map(|(id, _, _)| id.to_string()).collect();
        let named: Vec<&str> = MENUS.iter().flat_map(|(_, rows)| crate::menus_data::iter_items(rows)).filter_map(|item| item.command).collect();
        assert!(named.len() > 20, "the menus name commands");
        for command in named {
            assert!(catalogue.iter().any(|id| id == command), "{command} is not in the catalogue");
        }
    }

    /// View › Note colors switches the fill between volume and lane colors and saves the choice.
    #[test]
    fn kittest_view_note_colors_switches_mode_and_persists() {
        use crate::event_color::{NoteColors, note_colors, read_note_colors};
        use crate::smoke_tests::{build_harness, click_submenu_item, copy_synthetic_multi_diff, open_copied_map};
        let scratch = Scratch::new("kittest-note-colors");
        let (source, _) = copy_synthetic_multi_diff(&scratch);
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, source);
        let root = harness.state().app.data_root().to_path_buf();
        assert_eq!(note_colors(), NoteColors::Volume, "Volume is the default");

        click_submenu_item(&mut harness, "View", "Note colors", "Lane color");
        assert_eq!(note_colors(), NoteColors::Lane);
        assert_eq!(read_note_colors(&root), NoteColors::Lane, "the choice is saved");
        let lane = crate::event_color::resolve_hitsound_fill(note_colors(), false, Some(40), Some("#10b981"), None);
        assert_eq!(lane, egui::Color32::from_rgb(0x10, 0xb9, 0x81), "Lane color mode fills with the lane color");
        // A frame reads the saved choice back from the app's data folder (the restart path).
        let other = scratch.path("other-data");
        std::fs::create_dir_all(&other).unwrap();
        crate::event_color::set_note_colors(&other, NoteColors::Volume).unwrap();
        harness.run_steps(2);
        assert_eq!(note_colors(), NoteColors::Lane, "the app's saved choice is loaded again each session");

        click_submenu_item(&mut harness, "View", "Note colors", "Volume");
        assert_eq!(note_colors(), NoteColors::Volume);
        assert_eq!(read_note_colors(&root), NoteColors::Volume);
        let volume = crate::event_color::resolve_hitsound_fill(note_colors(), false, Some(40), Some("#10b981"), None);
        assert_eq!(volume, crate::theme::volume_colour(40), "Volume mode fills with the volume color");
    }

    /// Each toggle row reads back what it sets, both ways (the map-only one needs a map).
    #[test]
    fn a_toggle_row_reads_back_what_it_sets() {
        let scratch = Scratch::new("native-menu-toggles");
        let mut app = Application::with_data_root(scratch.path("data"));
        let ids = MENUS
            .iter()
            .flat_map(|(_, rows)| crate::menus_data::iter_items(rows))
            .filter_map(|item| (item.command.is_none() && toggle(&app, item.id).is_some() && item.id != "hsMode" && item.id != "tapRecord").then_some(item.id));
        let ids: Vec<&str> = ids.collect();
        // 11: View › Overview became a command (P3-02b SCR-1a), no longer a toggle row.
        // 12: Playback › Skin sounds only (IDEA-7).
        // 13: View › Reference guide (M4).
        // 14: View › Show sample set merges (M5).
        // 15: Edit › Default hitsounding.
        assert_eq!(ids.len(), 15, "{ids:?}");
        for id in ids {
            for on in [true, false, true] {
                set_toggle(&mut app, id, on);
                assert_eq!(toggle(&app, id), Some(on), "{id}");
            }
        }
    }

    /// Tauri `menuRules`, `keysoundsSafe` and `keysoundsOff`: rows grey out with nothing to act on,
    /// while busy/mid-stroke, and (hit edits) in Keysounds mode; Keysounds Undo/Redo follow the roll's history.
    #[test]
    fn menu_rows_follow_tauri_s_rules() {
        let idle = Rules { history_len: 2, history_position: 2, ..Rules::default() };
        assert!(!enabled("copy", true, &idle), "nothing selected");
        assert!(enabled("copy", true, &Rules { selection: 1, ..idle }));
        assert!(!enabled("copy", true, &Rules { selection: 1, keys_mode: true, ..idle }), "Keysounds hides the hits");
        assert!(!enabled("copy", true, &Rules { selection: 1, busy: true, ..idle }));
        assert!(enabled("undo", true, &idle));
        assert!(!enabled("undo", true, &Rules { history_position: 0, ..idle }), "nothing to undo");
        assert!(!enabled("redo", true, &idle), "at the newest step");
        assert!(enabled("redo", true, &Rules { history_position: 1, ..idle }));
        assert!(!enabled("undo", true, &Rules { keys_mode: true, keys_can_undo: false, ..idle }));
        assert!(enabled("undo", true, &Rules { keys_mode: true, keys_can_undo: true, ..idle }));
        assert!(!enabled("undo", true, &Rules { keys_mode: true, keys_can_undo: true, busy_job: true, ..idle }));
        assert!(!enabled("redo", true, &Rules { keys_mode: true, keys_can_redo: false, ..idle }));
        assert!(enabled("redo", true, &Rules { keys_mode: true, keys_can_redo: true, ..idle }));
        assert!(!enabled("redo", true, &Rules { keys_mode: true, keys_can_redo: true, busy_job: true, ..idle }));
        assert!(!enabled("editRange", true, &idle));
        assert!(enabled("editRange", true, &Rules { range: true, ..idle }));
        assert!(!enabled("soundSetPlacement", true, &idle));
        assert!(enabled("soundSetPlacement", true, &Rules { placement: true, ..idle }));
        assert!(!enabled("clearDrumStem", true, &idle), "no stem");
        assert!(enabled("toggleStemMonitor", true, &Rules { stem_loaded: true, ..idle }));
        assert!(enabled("deleteActiveLane", true, &Rules { active_lane_deletable: true, ..idle }));
        assert!(!enabled("revertOriginal", true, &idle));
        assert!(enabled("revertOriginal", true, &Rules { original_snapshot: true, ..idle }));
        assert!(!enabled("revertOriginal", true, &Rules { original_snapshot: true, keys_mode: true, ..idle }));
        assert!(!enabled("undoRevert", true, &Rules { undo_revert: true, keys_mode: true, ..idle }));
        assert!(!enabled("sharedBase", true, &Rules { keys_mode: true, ..idle }));
        assert!(enabled("sharedBase", true, &Rules { busy: true, busy_job: false, ..idle }), "document rule allows open stroke");
        assert!(!enabled("sharedBase", true, &Rules { busy_job: true, ..idle }));
        assert!(enabled("export", true, &Rules { keys_mode: true, ..idle }), "document rule stays on in Keysounds");
        let project = Rules { project: true, ..idle };
        assert!(enabled("exportToOsu", true, &project) && enabled("exportToOsu", true, &Rules { keys_mode: true, ..project }));
        assert!(!enabled("exportToOsu", true, &idle), "only a project has it");
        assert!(!enabled("exportToOsu", true, &Rules { busy_job: true, ..project }), "exportToOsu off while job runs");
        assert!(enabled("exportOsz", true, &idle), "exportOsz on when map is open");
        assert!(!enabled("exportOsz", false, &idle), "exportOsz off without map");
        assert!(enabled("exportOsz", true, &Rules { keys_mode: true, ..idle }), "exportOsz stays on in Keysounds");
        assert!(!enabled("exportOsz", true, &Rules { busy_job: true, ..idle }), "exportOsz off while job runs");
        assert!(enabled("save", true, &Rules { keys_mode: true, ..idle }), "keysoundsSafe stays on");
        assert!(enabled("play", true, &Rules { keys_mode: true, ..idle }), "keysoundsSafe stays on");
        for id in ["addBookmark", "previousBookmark", "nextBookmark"] {
            assert!(enabled(id, true, &Rules { keys_mode: true, ..idle }), "{id} stays on in Keysounds, like its key");
        }
        assert!(!enabled("paste", true, &Rules { keys_mode: true, ..idle }), "default edit off in Keysounds");
        assert!(!enabled("selectAll", true, &Rules { keys_mode: true, ..idle }), "default edit off in Keysounds");
        assert!(!enabled("addLane", true, &Rules { keys_mode: true, ..idle }), "default edit off in Keysounds");
        assert!(!enabled("save", true, &Rules { busy: true, ..idle }), "default edit off while busy/stroke");
        assert!(enabled("openMap", false, &idle), "idle row works with no map");
        assert!(enabled("audioOutput", false, &idle), "idle row works with no map");
        assert!(enabled("importOsz", false, &idle), "idle row works with no map");
        assert!(enabled("importOsz", true, &Rules { keys_mode: true, ..idle }), "idle row stays on in Keysounds");
        assert!(enabled("shortcuts", false, &idle), "idle row works with no map");
        assert!(enabled("shortcuts", true, &Rules { keys_mode: true, ..idle }), "idle row stays on in Keysounds");
        assert!(!enabled("openMap", false, &Rules { busy: true, ..idle }), "idle row off while busy");
        assert!(!enabled("importOsz", false, &Rules { busy: true, ..idle }), "idle row off while busy");
        assert!(!enabled("play", false, &idle), "map row off with no map");
        let rows = MENUS.iter().flat_map(|(_, rows)| crate::menus_data::iter_items(rows));
        assert!(!rows.into_iter().any(|item| item.id == "exportStyle"), "the dead \"Generate export style\" stub is gone from the Map menu (P3-01 S4)");
        assert!(enabled("generate", true, &idle), "generate opens when map is open and idle");
        assert!(!enabled("generate", false, &idle), "generate off without map");
        assert!(!enabled("generate", true, &Rules { keys_mode: true, ..idle }), "generate off in Keysounds");
        assert!(WINDOWS.contains(&"viewSettings"), "View > View settings… is wired to Preferences");
        assert!(enabled("viewSettings", true, &idle), "viewSettings opens when map is open and idle");
        assert!(!enabled("viewSettings", false, &idle), "viewSettings off without map");
        assert!(!enabled("viewSettings", true, &Rules { busy: true, ..idle }), "viewSettings off while busy");
        assert!(enabled("viewSettings", true, &Rules { keys_mode: true, ..idle }), "viewSettings stays on in Keysounds");
        assert!(enabled("mapPreview", true, &idle), "mapPreview on when map is open");
        assert!(!enabled("mapPreview", false, &idle), "mapPreview off without map");
        assert!(enabled("mapPreview", true, &Rules { keys_mode: true, ..idle }), "mapPreview stays on in Keysounds");
        assert!(!WINDOWS.contains(&"mapPreview"), "mapPreview renders as a Checkbox, not a plain WINDOWS button");
    }

    /// On the Overview every menu row is off except the read-only ones (plan P3-02b § 8.1 C1):
    /// each row is checked with every rule that could turn it on.
    #[test]
    fn overview_leaves_only_read_only_rows_on() {
        let allowed = [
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
            "jumpToTime",
            "copyOsuTimestamp",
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
            "difficulty",
            "keysounds",
            "previousBookmark",
            "nextBookmark",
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
            "quickStart",
            "extendedTour",
            "shortcuts",
            "helpWiki",
            "helpFaq",
            "helpBugReport",
            "freePlugins",
            "openCrashLogs",
        ];
        let most = Rules {
            selection: 3,
            range: true,
            placement: true,
            history_position: 1,
            history_len: 2,
            stem_loaded: true,
            active_lane_deletable: true,
            original_snapshot: true,
            undo_revert: true,
            project: true,
            ..Rules::default()
        };
        let rows = MENUS.iter().flat_map(|(_, rows)| crate::menus_data::iter_items(rows)).map(|item| item.id);
        for id in rows {
            let on = enabled(id, true, &Rules { overview: true, ..most });
            assert_eq!(on, allowed.contains(&id), "{id} on the Overview");
            assert_eq!(overview_allows(id), allowed.contains(&id), "{id} handler guard");
        }
        for id in ["importMidi", "importManiaHitsounds", "copyHitsounds", "generate", "addBookmark", "addLane", "tapRecord", "undo", "paste"] {
            assert!(!enabled(id, true, &Rules { overview: true, ..most }), "{id} edits the map");
        }
    }

    /// Playback › Skin sounds only is a checkbox that switches the session flag both ways (IDEA-7).
    #[test]
    fn kittest_playback_skin_sounds_only_menu_item_toggles_the_flag() {
        use crate::smoke_tests::{build_harness, click_menu_item, copy_fixture_map, open_copied_map};
        let scratch = Scratch::new("kittest-skin-sounds-only");
        let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Skin Only (Tests) [Test].osu");
        let mut harness = build_harness(&scratch);
        open_copied_map(&mut harness, map);
        assert!(!harness.state().app.skin_sounds_only());
        click_menu_item(&mut harness, "Playback", "Skin sounds only");
        assert!(harness.state().app.skin_sounds_only(), "the item switches it on");
        assert!(harness.state().app.error().is_none());
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
        click_menu_item(&mut harness, "Playback", "Skin sounds only");
        assert!(!harness.state().app.skin_sounds_only(), "and off again");
    }

    /// Skin sounds only can be switched off on every screen: Keysounds mode and the Overview too.
    #[test]
    fn skin_sounds_only_stays_on_in_keysounds_mode_and_on_the_overview() {
        let idle = Rules::default();
        assert!(enabled("skinSoundsOnly", true, &idle));
        assert!(enabled("skinSoundsOnly", true, &Rules { keys_mode: true, ..idle }), "Keysounds mode");
        assert!(enabled("skinSoundsOnly", true, &Rules { overview: true, ..idle }), "Overview");
        assert!(HOVER.iter().any(|(id, text)| *id == "skinSoundsOnly" && text.contains("Ignore beatmap hitsounds")));
    }

    #[test]
    fn open_map_has_ctrl_o_shortcut_in_catalogue() {
        let scratch = Scratch::new("native-menu-open-shortcut");
        let app = Application::with_data_root(scratch.path("data"));
        let open_keys = app.shortcuts().into_iter().find(|(id, _, _)| *id == "open").map(|(_, _, k)| k).unwrap_or_default();
        assert!(open_keys.iter().any(|k| k.eq_ignore_ascii_case("Ctrl+O")), "expected Ctrl+O for open, got {open_keys:?}");
    }
}
