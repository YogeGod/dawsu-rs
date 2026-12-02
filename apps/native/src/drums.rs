//! The Drums view (MAP.md W3-1): the drum rows on the timeline, the drum instrument slot (the piano
//! button with its list, and the Edit instrument icon beside it, as in Cubase), Drum Map Setup and
//! the Drum Map Editor. The drum logic is `dawsu_application::drum_view`'s; this draws it and sends
//! the same calls the Tauri app makes. The helpers below are ported from `lib/drumVst3.js` and
//! `lib/drumMapEditor.js`.

/// General MIDI drum notes (channel 10).
mod gm {
    pub const KICK: u8 = 36;
    pub const RIM: u8 = 37;
    pub const SNARE: u8 = 38;
    pub const CLAP: u8 = 39;
    pub const CLOSED_HI_HAT: u8 = 42;
    pub const PEDAL_HI_HAT: u8 = 44;
    pub const LOW_TOM: u8 = 45;
    pub const OPEN_HI_HAT: u8 = 46;
    pub const MID_TOM: u8 = 47;
    pub const CRASH: u8 = 49;
    pub const HIGH_TOM: u8 = 50;
    pub const RIDE: u8 = 51;
    pub const PERCUSSION: u8 = 39;
}

/// JS `\w` without the `u` flag: ASCII letters, digits and `_`.
fn word_char(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Where `parts` (joined by `[\s-]*`, as in `hi[\s-]*hat`) match at `at`: the end of the match.
fn phrase_at(text: &str, at: usize, parts: &[&str]) -> Option<usize> {
    let mut i = at;
    for (n, part) in parts.iter().enumerate() {
        if n > 0 {
            i += text[i..].chars().take_while(|c| c.is_whitespace() || *c == '-').map(char::len_utf8).sum::<usize>();
        }
        if !text[i..].starts_with(part) {
            return None;
        }
        i += part.len();
    }
    Some(i)
}

/// The end of a `\b(alt|alt…)\b` match starting at `at`.
fn match_at(text: &str, at: usize, alts: &[&[&str]]) -> Option<usize> {
    if word_char(text[..at].chars().next_back()) {
        return None;
    }
    alts.iter().filter_map(|parts| phrase_at(text, at, parts)).find(|&end| !word_char(text[end..].chars().next()))
}

/// `\b(alt|alt…)\b` matches somewhere in `text`.
fn bounded(text: &str, alts: &[&[&str]]) -> bool {
    text.char_indices().any(|(i, _)| match_at(text, i, alts).is_some())
}

/// `\bA\b.*\bB\b`: B after A on the same line (JS `.` matches no line break).
fn ordered(text: &str, a: &[&[&str]], b: &[&[&str]]) -> bool {
    text.char_indices().filter_map(|(i, _)| match_at(text, i, a)).any(|end| {
        let stop = text[end..].find(['\n', '\r', '\u{2028}', '\u{2029}']).map_or(text.len(), |n| end + n);
        let line = &text[..stop];
        line.char_indices().any(|(j, _)| j >= end && match_at(line, j, b).is_some())
    })
}

/// `drumRowToMidiNote`: the row's own note, else the General MIDI note its name suggests (Kick 36,
/// Snare 38, Hi-Hat 42…), else 39.
pub fn drum_row_to_midi_note(name: &str, midi_note: Option<u8>) -> u8 {
    if let Some(note) = midi_note.filter(|n| *n <= 127) {
        return note;
    }
    // String(x).trim().toLowerCase().replace(/[_/]+/g, " "): each run of `_` and `/` is one space.
    let mut text = String::new();
    let mut in_run = false;
    for c in name.trim().to_lowercase().chars() {
        let separator = c == '_' || c == '/';
        if !separator {
            text.push(c);
        } else if !in_run {
            text.push(' ');
        }
        in_run = separator;
    }
    if text.is_empty() {
        return gm::PERCUSSION;
    }
    let text = text.as_str();
    let has = |alts: &[&[&str]]| bounded(text, alts);
    let then = |a: &[&[&str]], b: &[&[&str]]| ordered(text, a, b);
    let hat: &[&[&str]] = &[&["hat"], &["hh"]];
    let tom: &[&[&str]] = &[&["tom"]];
    if has(&[&["rim"], &["rimshot"], &["cross", "stick"], &["side", "stick"]]) {
        gm::RIM
    } else if has(&[&["clap"]]) {
        gm::CLAP
    } else if has(&[&["kick"], &["bd"], &["bass", "drum"]]) {
        gm::KICK
    } else if has(&[&["snare"], &["sd"]]) {
        gm::SNARE
    } else if then(&[&["pedal"]], hat) || then(hat, &[&["pedal"]]) {
        gm::PEDAL_HI_HAT
    } else if then(&[&["open"]], hat) || then(hat, &[&["open"]]) || has(&[&["ohh"]]) {
        gm::OPEN_HI_HAT
    } else if then(&[&["closed"]], hat) || has(&[&["hi", "hat"], &["hh"], &["chh"], &["hat"]]) {
        gm::CLOSED_HI_HAT
    } else if then(&[&["high"], &["hi"]], tom) || then(tom, &[&["high"], &["hi"], &["1"]]) {
        gm::HIGH_TOM
    } else if then(&[&["low"], &["floor"]], tom) || then(tom, &[&["low"], &["floor"], &["3"]]) {
        gm::LOW_TOM
    } else if has(tom) {
        gm::MID_TOM
    } else if has(&[&["crash"], &["china"], &["splash"]]) {
        gm::CRASH
    } else if has(&[&["ride"], &["bell"]]) {
        gm::RIDE
    } else {
        gm::PERCUSSION
    }
}

/// `formatHostLatency`: one audio block's length ("10.7 ms" for 512 frames at 48 kHz).
pub fn format_host_latency(block_frames: u32, sample_rate: u32) -> String {
    let frames = if block_frames == 0 { 512 } else { block_frames }.max(32);
    let rate = if sample_rate == 0 { 48000 } else { sample_rate }.max(8000);
    format!("{:.1} ms", f64::from(frames) / f64::from(rate) * 1000.0)
}

/// `formatMidiNoteLabel`: "C1 (36)", or "Unassigned".
pub fn format_midi_note_label(note: Option<u8>) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    match note.filter(|n| *n <= 127) {
        Some(n) => format!("{}{} ({n})", NAMES[usize::from(n % 12)], i32::from(n / 12) - 2),
        None => "Unassigned".into(),
    }
}

/// `formatChokeGroup`: choke group 1 is "A", 2 is "B".
pub fn format_choke_group(group: Option<u8>) -> &'static str {
    match group {
        Some(1) => "A",
        Some(2) => "B",
        _ => "None",
    }
}

/// `groupDrumPresets`: the free and standard presets, then the GGD and pro ones.
pub fn group_drum_presets<'a>(presets: &[&'a str]) -> (Vec<&'a str>, Vec<&'a str>) {
    presets.iter().partition(|name| {
        let lower = name.to_lowercase();
        !["ggd", "garstka", "invasion", "superior", "sd3"].iter().any(|k| lower.contains(k))
    })
}

use dawsu_application::{
    Application,
    drum_view::{DrumMapAction, DrumView, DrumViewSnapshot},
    view::SceneSnapshot,
};
use eframe::egui::{self, RichText};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// One scanned VST3 instrument in the slot's list.
#[derive(Clone, Debug)]
struct Choice {
    name: String,
    vendor: String,
    path: PathBuf,
    uid: String,
}

/// What the Drums view holds between frames: its windows, the scanned instruments, the MIDI notes
/// being typed in Drum Map Setup.
#[derive(Default)]
pub struct DrumUi {
    pub setup: bool,
    pub editor: bool,
    /// Bounce VST3 Kit… was picked (the app opens the dialog).
    pub bounce: bool,
    /// VST3 Settings & State… was picked.
    pub advanced: bool,
    /// Set once when opening a `starterMode == "vst3_kit"` map with no VST3 loaded (PR #174).
    pub force_open_picker: bool,
    plugins: Option<Vec<Choice>>,
    sidecar: bool,
    scanning: bool,
    /// The MIDI notes being typed, by row, for the drum view's revision they were typed in: a move,
    /// a preset or a file changes which drum a row is, so the old text is dropped.
    notes: HashMap<usize, String>,
    notes_rev: u64,
}

impl DrumUi {
    /// A drum window is open: the timeline's keys wait (Tauri `setModalOpen("drum-studio")`).
    pub fn modal(&self) -> bool {
        self.setup || self.editor
    }
}

fn report(app: &mut Application, result: Result<(), String>) {
    if let Err(error) = result {
        app.set_error(Some(error));
    }
}

/// Reads the VST3 scan: the running scan's result, or the plug-ins the last scan cached.
fn poll_scan(app: &mut Application, state: &mut DrumUi) {
    let Some(result) = app.poll_vst3_scan() else { return };
    state.scanning = false;
    match result {
        Ok(found) => {
            state.sidecar = found.sidecar_available;
            let mut choices: Vec<Choice> = found
                .plugins
                .into_iter()
                .filter(|p| p.is_instrument)
                .map(|p| Choice { name: p.name, vendor: p.vendor, uid: p.uid, path: p.path })
                .collect();
            choices.sort_by_key(|c| c.name.to_lowercase());
            state.plugins = Some(choices);
        }
        Err(error) => {
            state.plugins = Some(Vec::new());
            app.set_error(Some(format!("Scan VST3: {error}")));
        }
    }
}

fn set_view(app: &mut Application, drums: &mut DrumView, on: bool) {
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    let result = drums.open_or_toggle_and_sync(app, &map, None, on);
    report(app, result);
}

fn act(app: &mut Application, drums: &mut DrumView, action: DrumMapAction) {
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    let result = drums.apply_action_and_sync(app, &map, action);
    report(app, result);
}

/// The Hitsounds / Drums / Keysounds mode pills (`chrome::pill_compact`), polling any active VST3
/// scan. Returns `true` when Keysounds mode was just entered.
pub fn mode_bar_compact(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    view: Option<&DrumViewSnapshot>,
    state: &mut DrumUi,
    keys: &mut bool,
    compact: bool,
) -> bool {
    if state.scanning {
        poll_scan(app, state);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    let enabled = view.is_some_and(|v| v.enabled);
    let open = app.document().is_some();
    let pill = |ui: &mut egui::Ui, icon: &str, text: &str, on: bool| {
        ui.add_enabled_ui(open, |ui| {
            crate::chrome::pill_compact(
                ui,
                crate::chrome::Pill {
                    font: 12.0,
                    icon_size: 13.0,
                    ..crate::chrome::Pill::new(Some(icon), text, on)
                },
                compact,
            )
        })
        .inner
    };
    if pill(ui, "ModeHitsounds", "Hitsounds", !enabled && !*keys).on_hover_text("The hitsound lanes").clicked() {
        *keys = false;
        if enabled {
            set_view(app, drums, false);
        }
    }
    let hint = if enabled { "Drum Map Setup: which lane each drum plays" } else { "Show the lanes as drum rows" };
    if pill(ui, "ModeDrums", "Drums", enabled && !*keys).on_hover_text(hint).clicked() {
        if enabled && !*keys {
            state.setup = true;
        } else if !enabled {
            set_view(app, drums, true);
        }
        *keys = false;
    }
    let entered = pill(ui, "ModeKeysounds", "Keysounds", *keys).on_hover_text("Melodic Keysounding (Piano Roll)").clicked() && !*keys;
    if entered {
        *keys = true;
    }
    entered
}

/// Conditional Drum VST3 instrument slot + `EditInstrument` button wrapped in its own black well
/// for the scrollable center ribbon strip (keeps pinned Left Modes compact even in Drums mode).
/// Returns `true` when rendered so the caller can emit a trailing gap.
#[allow(dead_code)]
pub fn drum_instrument_well(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    view: Option<&DrumViewSnapshot>,
    state: &mut DrumUi,
    keys: bool,
) -> bool {
    let enabled = view.is_some_and(|v| v.enabled);
    let live = app.drum_vst().map(|v| {
        (v.plugin_name.clone(), v.plugin_uid.clone().unwrap_or_default(), v.plugin_path.clone(), v.is_enabled(), v.routed_notes().len())
    });
    if (enabled && !keys) || live.is_some() || state.force_open_picker {
        crate::chrome::well(ui, 32.0, |ui| instrument_slot(ui, app, drums, live, state));
        true
    } else {
        false
    }
}

/// The Hitsounds / Drums / Keysounds switch (the Tauri toolbar's mode buttons: Drums again opens
/// Drum Map Setup) and, in the Drums view or with a VST3 loaded, the drum instrument slot. True
/// when Keysounds mode was just entered.
pub fn mode_bar(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, view: Option<&DrumViewSnapshot>, state: &mut DrumUi, keys: &mut bool) -> bool {
    let entered = mode_bar_compact(ui, app, drums, view, state, keys, false);
    let enabled = view.is_some_and(|v| v.enabled);
    let live = app.drum_vst().map(|v| {
        (v.plugin_name.clone(), v.plugin_uid.clone().unwrap_or_default(), v.plugin_path.clone(), v.is_enabled(), v.routed_notes().len())
    });
    if (enabled && !*keys) || live.is_some() || state.force_open_picker {
        instrument_slot(ui, app, drums, live, state);
    }
    entered
}

/// True when a drum VST3 choice matches the already-loaded instrument by UID or path (PR #172).
pub(crate) fn is_same_drum_vst(loaded_uid: &str, loaded_path: &str, choice_uid: &str, choice_path: &str) -> bool {
    (!loaded_uid.is_empty() && !choice_uid.is_empty() && loaded_uid == choice_uid)
        || (!loaded_path.is_empty() && !choice_path.is_empty() && loaded_path == choice_path)
}

fn rebuild_from_instrument(app: &mut Application, drums: &mut DrumView) {
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    let plugin_name = app.drum_vst().map(|v| v.plugin_name.clone());
    match drums.build_from_instrument(app, &map, plugin_name.as_deref(), false, Some(true), true) {
        Ok(summary) => {
            crate::toasts::show(crate::toasts::Input {
                tone: "success",
                title: format!("Rebuilt {} drum map", summary.kit_name),
                body: format!("{} kit pieces mapped to MIDI.", summary.row_count),
                ..Default::default()
            });
        }
        Err(error) => app.set_error(Some(format!("Rebuild Drum Map: {error}"))),
    }
}

/// The drum instrument slot: the piano button names what plays the kit and opens the list (the
/// built-in kits, the scanned VST3 instruments, Scan, Drum Map…); the Edit instrument icon beside
/// it opens the loaded VST3's own window.
fn instrument_slot(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, live: Option<(String, String, String, bool, usize)>, state: &mut DrumUi) {
    let active = live.as_ref().filter(|l| l.3);
    let name = active.map_or("Samples".to_string(), |l| l.0.clone());
    // Tauri's instrument chip: the piano icon and the name in 12 px semibold accent, cut at about
    // 140 px, then ▾; lit while an instrument plays the kit.
    let p = crate::theme::palette();
    let short = if name.chars().count() > 18 { format!("{}…", name.chars().take(17).collect::<String>()) } else { name.clone() };
    let ink = if active.is_some() { p.accent } else { p.text };
    let text = egui::RichText::new(format!("{short} ▾")).size(12.0).color(ink);
    let button = match crate::chrome::icon(ui.ctx(), "Piano") {
        Some(t) => egui::Button::image_and_text(egui::Image::new((t.id(), egui::vec2(13.0, 13.0))).tint(ink), text),
        None => egui::Button::new(text),
    };
    let button = button.fill(if active.is_some() { p.selected } else { egui::Color32::TRANSPARENT }).corner_radius(4).min_size(egui::vec2(0.0, 26.0));
    let stay = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let menu = egui::containers::menu::MenuButton::from_button(button).config(stay).ui(ui, |ui| {
        // The scan's list as it is now (another scan, the Keysounds one too, may have ended since).
        if !state.scanning {
            poll_scan(app, state);
        }
        let status = if state.scanning {
            "Scanning VST3 plug-ins… the first scan takes a few minutes".to_string()
        } else if state.sidecar {
            format!("Host ready · {}", format_host_latency(512, 48000))
        } else {
            "Built-in mode".to_string()
        };
        ui.label(RichText::new(status).weak().small());
        ui.separator();
        ui.label(RichText::new("Built-in").strong().small());
        for kit in ["dawsu! Stock Kit", "Custom Multi-Sampler"] {
            // Either kit means the lanes' own samples play: the loaded VST3 is switched off, not unloaded.
            if ui.add(egui::Button::selectable(active.is_none() && kit == "dawsu! Stock Kit", kit)).clicked() {
                if live.is_some() {
                    app.set_drum_vst_enabled(false);
                }
                ui.close();
            }
        }
        ui.label(RichText::new("VST3 instruments").strong().small());
        let plugins = state.plugins.clone().unwrap_or_default();
        if plugins.is_empty() {
            ui.label(RichText::new(if state.scanning { "Scanning…" } else { "None found: Scan VST3" }).weak());
        }
        // A long list scrolls, so Scan, Drum Map and Bounce stay at the bottom edge (as in Tauri).
        egui::ScrollArea::vertical().id_salt("drum-instruments").max_height(320.0).show(ui, |ui| {
        for choice in plugins {
            let choice_path = choice.path.to_string_lossy();
            let on = active.is_some_and(|l| is_same_drum_vst(&l.1, &l.2, &choice.uid, &choice_path));
            let label = if choice.vendor.is_empty() { choice.name.clone() } else { format!("{} · {}", choice.name, choice.vendor) };
            if ui.add(egui::Button::selectable(on, label)).clicked() {
                let same = live.as_ref().is_some_and(|l| is_same_drum_vst(&l.1, &l.2, &choice.uid, &choice_path));
                if same {
                    app.set_drum_vst_enabled(true);
                } else {
                    let loaded = app.load_drum_vst(choice.path.clone(), Some(choice.uid.clone()).filter(|u| !u.is_empty())).map_err(|e| e.to_string());
                    if loaded.is_ok() {
                        drums.sync_app(app);
                        if let Some(map) = app.document().map(|d| d.path.clone())
                            && let Ok(summary) = drums.build_from_instrument(app, &map, Some(&choice.name), false, None, false)
                        {
                            crate::toasts::show(crate::toasts::Input {
                                tone: "success",
                                title: format!("Built {} drum map", summary.kit_name),
                                body: format!("{} kit pieces mapped to MIDI.", summary.row_count),
                                ..Default::default()
                            });
                        }
                    }
                    report(app, loaded.map(|_| ()));
                }
                ui.close();
            }
        }
        });
        ui.separator();
        // Clicking Scan VST3 keeps the popover open (PR #172).
        if ui.add_enabled(!state.scanning, egui::Button::new(if state.scanning { "Scanning…" } else { "Scan VST3" })).clicked() {
            app.spawn_vst3_scan(false);
            state.scanning = true;
        }
        if ui.add_enabled(live.is_some(), egui::Button::new("Rebuild from instrument")).on_hover_text("Rebuild rows and MIDI notes from the loaded drum VST3").clicked() {
            rebuild_from_instrument(app, drums);
            ui.close();
        }
        if ui.button("Drum Map…").clicked() {
            state.editor = true;
            ui.close();
        }
        if ui.button("VST3 Settings & State…").clicked() {
            state.advanced = true;
            ui.close();
        }
        if ui.button("Bounce VST3 Kit…").clicked() {
            state.bounce = true;
            ui.close();
        }
    });
    if std::mem::take(&mut state.force_open_picker) {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&menu.0));
    }
    let title = match &live {
        Some((plugin, _, _, true, lanes)) => format!("Drum instrument: {plugin} plays {lanes} lanes. Click to choose another"),
        _ => "Drum instrument: the lanes' samples play. Click to choose a VST3 instrument".to_string(),
    };
    menu.0.on_hover_text(title);
    let loaded = live.as_ref().map(|l| l.0.clone());
    let edit = ui.add_enabled_ui(loaded.is_some(), |ui| crate::chrome::icon_button(ui, "EditInstrument", egui::vec2(31.0, 26.0), 13.0, egui::Color32::TRANSPARENT, p.selected, false, p.text)).inner;
    let edit = edit.on_hover_text(loaded.as_ref().map_or("Load a VST3 instrument first".into(), |n| format!("Open {n}'s window")));
    if edit.clicked() {
        let result = app.open_drum_vst_editor();
        report(app, result);
    }
}

/// Drum Map Setup and the Drum Map Editor, when open.
pub fn windows(ctx: &egui::Context, app: &mut Application, drums: &mut DrumView, view: Option<&DrumViewSnapshot>, scene: Option<&SceneSnapshot>, state: &mut DrumUi) {
    let Some(view) = view else {
        state.setup = false;
        state.editor = false;
        return;
    };
    if state.notes_rev != drums.revision() {
        state.notes.clear();
        state.notes_rev = drums.revision();
    }
    if state.setup {
        let mut setup = true;
        let mut spec = crate::chrome::ModalSpec::new("drum-map-setup", "Drum Map Setup", 760.0);
        spec.radius = 12;
        spec.backdrop_alpha = 166;
        spec.max_height = 640.0;
        crate::chrome::modal_frame(ctx, spec, &mut setup, |m| {
            m.body(|ui| map_setup(ui, app, drums, view, scene, state));
            let mut close_now = false;
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::primary_button(ui, "Done", true).clicked() {
                        close_now = true;
                    }
                });
            });
            if close_now {
                m.close();
            }
        });
        state.setup = setup;
    }
    if state.editor {
        let mut editor = true;
        let mut spec = crate::chrome::ModalSpec::new("drum-map-editor", "Drum Map Editor", 720.0);
        spec.radius = 12;
        spec.backdrop_alpha = 166;
        spec.max_height = 640.0;
        crate::chrome::modal_frame(ctx, spec, &mut editor, |m| {
            m.body(|ui| map_editor(ui, app, drums, view));
            let mut close_now = false;
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::primary_button(ui, "Done", true).clicked() {
                        close_now = true;
                    }
                });
            });
            if close_now {
                m.close();
            }
        });
        state.editor = editor;
    }
}

fn preset_picker(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, view: &DrumViewSnapshot, grouped: bool) {
    let custom = !view.presets.contains(&view.name.as_str());
    let shown = if custom { format!("{} (custom file)", view.name) } else { view.name.clone() };
    egui::ComboBox::from_id_salt(("drum-preset", grouped)).selected_text(shown).width(300.0).show_ui(ui, |ui| {
        let groups = if grouped {
            let (free, pro) = group_drum_presets(&view.presets);
            vec![("Free & Standard", free), ("GGD & Pro", pro)]
        } else {
            vec![("", view.presets.clone())]
        };
        for (title, presets) in groups {
            if !title.is_empty() && !presets.is_empty() {
                ui.label(RichText::new(title).weak().small());
            }
            for name in presets {
                if ui.selectable_label(name == view.name, name).clicked() && name != view.name {
                    act(app, drums, DrumMapAction::LoadBuiltin { name: name.to_string() });
                }
            }
        }
    });
}

/// Which lane each drum row plays, its order and MIDI note (Tauri `openDrumMapSetup`).
fn map_setup(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, view: &DrumViewSnapshot, scene: Option<&SceneSnapshot>, state: &mut DrumUi) {
    ui.horizontal(|ui| {
        preset_picker(ui, app, drums, view, false);
        if ui.button("Open .dawsudrum file…").clicked()
            && let Some(map) = app.document().map(|d| d.path.clone())
            && let Some(file) = rfd::FileDialog::new().set_title("Open drum map").add_filter("Drum maps", &["dawsudrum", "drm", "nka"]).pick_file()
        {
            let result = drums.open_or_toggle_and_sync(app, &map, Some(&file), true);
            report(app, result);
        }
    });
    // The lanes a row can play: the lane's name, with its sample when that says more.
    let choices: Vec<(String, String)> = view
        .lanes
        .iter()
        .map(|item| {
            let sample = scene.and_then(|s| s.lanes.iter().find(|l| l.source_key == item.scene_key || l.key == item.scene_key)).and_then(|l| l.sample.clone());
            let label = match sample {
                Some(sample) if !item.name.contains(&sample) => format!("{} ({sample})", item.name),
                _ => item.name.clone(),
            };
            (item.key.clone(), label)
        })
        .collect();
    let live = app.drum_vst().is_some_and(|v| v.is_enabled());
    let rows = view.rows.len();
    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        egui::Grid::new("drum-setup").striped(true).num_columns(7).show(ui, |ui| {
            for row in &view.rows {
                let name = RichText::new(&row.name);
                ui.label(if row.assigned { name } else { name.color(crate::theme::palette().secondary) });
                let current = row.lane_key.as_ref().filter(|k| row.assigned && choices.iter().any(|(c, _)| c == *k));
                let shown = current.and_then(|k| choices.iter().find(|(c, _)| c == k)).map_or("Unassigned".to_string(), |(_, l)| l.clone());
                egui::ComboBox::from_id_salt(("drum-lane", row.index)).selected_text(shown).width(290.0).show_ui(ui, |ui| {
                    if ui.selectable_label(current.is_none(), "Unassigned").clicked() && current.is_some() {
                        act(app, drums, DrumMapAction::AssignRow { row_index: row.index, lane_key: None });
                    }
                    for (key, label) in &choices {
                        if ui.selectable_label(current == Some(key), label).clicked() && current != Some(key) {
                            act(app, drums, DrumMapAction::AssignRow { row_index: row.index, lane_key: Some(key.clone()) });
                        }
                    }
                });
                if ui.add_enabled(row.index > 0, egui::Button::new("↑")).on_hover_text("Move up").clicked() {
                    act(app, drums, DrumMapAction::MoveRow { from_index: row.index, to_index: row.index - 1 });
                }
                if ui.add_enabled(row.index + 1 < rows, egui::Button::new("↓")).on_hover_text("Move down").clicked() {
                    act(app, drums, DrumMapAction::MoveRow { from_index: row.index, to_index: row.index + 1 });
                }
                // The row's MIDI note: empty keeps sample playback; the hint is the note its name suggests.
                let note = drum_row_to_midi_note(&row.name, row.midi_note);
                let text = state.notes.entry(row.index).or_insert_with(|| row.midi_note.map(|n| n.to_string()).unwrap_or_default());
                let field = ui.add(egui::TextEdit::singleline(text).hint_text(note.to_string()).desired_width(40.0)).on_hover_text("MIDI note 0–127 (clear to stay on sample playback)");
                if field.lost_focus() {
                    let typed = text.trim().to_string();
                    let next = if typed.is_empty() { None } else { typed.parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| n.round().clamp(0.0, 127.0) as u8) };
                    if next != row.midi_note {
                        act(app, drums, DrumMapAction::SetMidiNote { row_index: row.index, midi_note: next });
                    }
                    state.notes.remove(&row.index);
                }
                let badge = ui.add_enabled(live, egui::Button::new(format!("▶ {note}")).small()).on_hover_text(format!("Audition MIDI note {note} on the live Drum VST3"));
                if badge.clicked()
                    && let Some(vst) = app.drum_vst()
                {
                    vst.preview(note, 100);
                }
                if row.merged_lane_keys.len() > 1 {
                    ui.label(RichText::new(format!("+{} merged", row.merged_lane_keys.len() - 1)).weak().small()).on_hover_text(row.merged_lane_keys.join("\n"));
                } else {
                    ui.label("");
                }
                ui.end_row();
            }
        });
    });
    ui.horizontal(|ui| {
        let mut auto = view.auto_detect;
        if ui.checkbox(&mut auto, "Auto-detect on open").changed() {
            act(app, drums, DrumMapAction::SetAutoDetect { on: auto });
        }
        let mut hide = view.hide_unassigned;
        if ui.checkbox(&mut hide, "Hide unassigned rows").changed() {
            act(app, drums, DrumMapAction::SetHideUnassigned { on: hide });
        }
        if ui.button("Auto-detect now").on_hover_text("Match the drum rows to this mapset's samples by their sound").clicked() {
            act(app, drums, DrumMapAction::AutoDetect);
        }
    });
}

/// MIDI notes, choke groups, presets and .dawsudrum files (the Tauri Drum Map Editor).
fn map_editor(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, view: &DrumViewSnapshot) {
    let map = app.document().map(|d| d.path.clone());
    ui.horizontal_wrapped(|ui| {
        preset_picker(ui, app, drums, view, true);
        let can_rebuild = app.drum_vst().is_some();
        if ui.add_enabled(can_rebuild, egui::Button::new("Rebuild from instrument")).on_hover_text(if can_rebuild { "Rebuild rows and MIDI notes from the loaded drum VST3" } else { "Load a Drum VST3 instrument first" }).clicked() {
            rebuild_from_instrument(app, drums);
        }
        if ui.button("Import…").clicked()
            && let Some(map) = &map
            && let Some(file) = rfd::FileDialog::new().set_title("Import drum map").add_filter("Drum maps", &["dawsudrum", "drm", "nka"]).pick_file()
        {
            let result = drums.load_and_sync(app, map, &file);
            report(app, result);
        }
        if ui.button("Save .dawsudrum…").clicked() {
            let result = export(app, drums);
            report(app, result);
        }
    });
    ui.label(RichText::new("Test plays nothing? Set your drum plug-in's note mapping to General MIDI.").weak().small());
    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
        egui::Grid::new("drum-editor").striped(true).num_columns(4).show(ui, |ui| {
            for row in &view.rows {
                ui.label(&row.name);
                ui.label(format_midi_note_label(row.midi_note));
                if ui.button("▶ Test").clicked()
                    && let Some(vst) = app.drum_vst()
                {
                    vst.preview(row.midi_note.unwrap_or(36), 110);
                }
                egui::ComboBox::from_id_salt(("drum-choke", row.index)).selected_text(format_choke_group(row.choke_group)).show_ui(ui, |ui| {
                    for group in [None, Some(1), Some(2)] {
                        if ui.selectable_label(row.choke_group == group, format_choke_group(group)).clicked()
                            && row.choke_group != group
                            && let Some(map) = &map
                        {
                            let result = drums.set_row_choke_group_and_sync(app, map, row.index, group);
                            report(app, result);
                        }
                    }
                });
                ui.end_row();
            }
        });
    });
}

/// Saves the active drum map as a .dawsudrum file, as the Tauri `export_dawsudrum` action does.
fn export(app: &Application, drums: &DrumView) -> Result<(), String> {
    let kit = drums.active_map(app).ok_or("Open a drum map first.")?;
    let Some(path) = rfd::FileDialog::new().set_title("Save drum map").set_file_name(format!("{}.dawsudrum", kit.name)).add_filter("dawsu! drum map", &["dawsudrum"]).save_file() else {
        return Ok(());
    };
    let text = dawsu_hitsounding::drums::write_dawsudrum(kit).map_err(|e| e.to_string())?;
    dawsu_foundation::safe_write::write_new(Path::new(&path), text.as_bytes()).map_err(|e| e.to_string())?;
    // Tauri `DrumStudioHost`'s toast for a saved map.
    crate::toasts::show(crate::toasts::Input { tone: "success", title: "Saved drum map".into(), body: path.display().to_string(), ..Default::default() });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::lanes::HeaderRow;
    use crate::timeline::{Lanes, drum_lanes_of, lanes_of};
    use dawsu_application::{PointerPhase, view::snapshot_view};
    use dawsu_editor::tools::ToolKind;
    use dawsu_test_support::Scratch;

    /// Drum hitnormal, a normal hit with a drum clap, a drum hit with a drum finish, a soft whistle.
    const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,3:0:0:0:\n256,192,1500,1,8,1:3:0:0:\n256,192,2000,1,4,3:3:0:0:\n256,192,2500,1,2,2:2:0:0:\n";

    fn open(name: &str) -> (Scratch, Application) {
        let scratch = Scratch::new(name);
        let map = scratch.path("Artist - Song (Me) [Hard].osu");
        std::fs::write(&map, MAP).unwrap();
        let mut app = Application::with_data_root(scratch.path("data"));
        app.request_open(map);
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        (scratch, app)
    }

    /// The rows the native timeline shows, as main.rs builds them: drum rows while the kit is on.
    fn shown(app: &Application, drums: &DrumView) -> (Lanes, Option<Vec<dawsu_application::drum_view::DrumRowSnapshot>>) {
        let scene = snapshot_view(app, true).scene.unwrap();
        let keys: Vec<(String, String)> = scene.lanes.iter().map(|l| (l.key.clone(), l.source_key.clone())).collect();
        let decorated = drums.build_decorated_view(app, Some((scene.lane_order.as_slice(), keys.as_slice())));
        match decorated.filter(|d| d.drum_view.enabled).and_then(|d| d.drum_rows) {
            Some(rows) => (drum_lanes_of(&scene, &rows), Some(rows)),
            None => (lanes_of(&scene), None),
        }
    }

    fn load_kit(app: &mut Application, drums: &mut DrumView) {
        drums.sync_on_document_open(app);
        let map = app.document().unwrap().path.clone();
        let name = dawsu_hitsounding::drums::DEFAULT_OSU_KIT_NAME.to_string();
        drums.apply_action_and_sync(app, &map, DrumMapAction::LoadBuiltin { name }).unwrap();
    }

    /// With a kit on, the timeline shows the backend's drum rows in their order and names, each with
    /// the hits of every lane merged on it; nothing is added to them.
    #[test]
    fn the_drums_view_shows_the_backends_drum_rows() {
        let (_scratch, mut app) = open("native-drum-rows");
        let mut drums = DrumView::for_editor();
        let (plain, _) = shown(&app, &drums);
        load_kit(&mut app, &mut drums);
        let (lanes, rows) = shown(&app, &drums);
        let rows = rows.expect("the kit is on");
        assert!(!rows.is_empty());
        let names: Vec<String> = lanes.header.iter().map(|h| match h {
            HeaderRow::Lane(i) => lanes.rows[*i].name.clone(),
            HeaderRow::Drum { name, .. } => name.clone(),
            HeaderRow::Folder { .. } => panic!("no folders in the Drums view"),
        }).collect();
        let want: Vec<String> = rows.iter().map(|r| r.name.clone().unwrap_or_else(|| lanes.rows.iter().find(|l| Some(l.scene_row) == r.row).unwrap().name.clone())).collect();
        assert_eq!(names, want);
        let hits_of = |row: usize| plain.rows.iter().find(|r| r.scene_row == row).map_or(0, |r| r.hits_ms.len());
        let mut shown_hits = 0;
        for (header, drum) in lanes.header.iter().zip(&rows) {
            if let HeaderRow::Lane(i) = header {
                let members = if drum.rows.is_empty() { vec![drum.row.unwrap()] } else { drum.rows.clone() };
                assert_eq!(lanes.rows[*i].hits_ms.len(), members.iter().map(|&m| hits_of(m)).sum::<usize>(), "{:?}", drum.name);
                shown_hits += lanes.rows[*i].hits_ms.len();
            }
        }
        assert!(shown_hits > 0, "the drum rows carry the map's hits");
    }

    /// Turning the Drums view off shows the lanes exactly as before it was on.
    #[test]
    fn turning_the_drums_view_off_shows_the_lanes_again() {
        let (_scratch, mut app) = open("native-drum-off");
        let mut drums = DrumView::for_editor();
        let (before, _) = shown(&app, &drums);
        load_kit(&mut app, &mut drums);
        let map = app.document().unwrap().path.clone();
        drums.open_or_toggle_and_sync(&mut app, &map, None, false).unwrap();
        let (after, rows) = shown(&app, &drums);
        assert!(rows.is_none());
        assert_eq!(after, before);
    }

    /// Draw on a drum row puts the hit on that drum's lane, and Undo takes it away.
    #[test]
    fn draw_on_a_drum_row_places_a_hit_on_its_lane() {
        let (_scratch, mut app) = open("native-drum-draw");
        let mut drums = DrumView::for_editor();
        load_kit(&mut app, &mut drums);
        let (lanes, _) = shown(&app, &drums);
        let visible: Vec<usize> = lanes.header.iter().filter_map(|h| match h { HeaderRow::Lane(i) => Some(lanes.rows[*i].scene_row), _ => None }).collect();
        let target = lanes.rows.iter().find(|r| !r.hits_ms.is_empty()).expect("a drum row with hits");
        let (row, before) = (target.scene_row, target.hits_ms.len());
        app.set_snap_options(false, 1, 4, dawsu_editor::tempo::SnapMode::Grid);
        app.set_tool(ToolKind::Draw);
        let none = egui::Modifiers::NONE;
        crate::tools::pointer(&mut app, PointerPhase::Down, 3000.0, row as i32, (0.0, 0.0), false, 1, none, (&visible, &[]), None);
        crate::tools::pointer(&mut app, PointerPhase::Up, 3000.0, row as i32, (0.0, 0.0), false, 1, none, (&visible, &[]), None);
        drums.sync_on_document_open(&mut app);
        let count = |app: &Application, drums: &DrumView| shown(app, drums).0.rows.iter().find(|r| r.scene_row == row).map_or(0, |r| r.hits_ms.len());
        assert_eq!(count(&app, &drums), before + 1);
        let plain_has = |app: &Application| {
            let scene = snapshot_view(app, true).scene.unwrap();
            lanes_of(&scene).rows.iter().find(|r| r.scene_row == row).is_some_and(|r| r.hits_ms.contains(&3000.0))
        };
        assert!(plain_has(&app), "the hit is on the drum's own lane");
        app.command("undo");
        drums.sync_on_document_open(&mut app);
        assert_eq!(count(&app, &drums), before);
        assert!(!plain_has(&app));
    }

    // Recorded from the originals (lib/drumVst3.js, lib/drumMapEditor.js) run in Node, 2026-11-30.
    // A 128 note stays out of the Rust cases: a drum row's note is a u8 that the backend caps at 127.
    const NOTES: [(&str, u8); 101] = [
        ("Kick", 36),
        ("kick 2", 36),
        ("BD", 36),
        ("Bass Drum", 36),
        ("bass-drum", 36),
        ("bassdrum", 36),
        ("Snare", 38),
        ("SD", 38),
        ("snare rim", 37),
        ("Rimshot", 37),
        ("Rim", 37),
        ("rim shot", 37),
        ("Cross Stick", 37),
        ("cross-stick", 37),
        ("crossstick", 37),
        ("cross.stick", 39),
        ("side stick", 37),
        ("Side-Stick", 37),
        ("Clap", 39),
        ("hand clap", 39),
        ("handclap", 39),
        ("Hi-Hat", 42),
        ("hihat", 42),
        ("hi hat", 42),
        ("HH", 42),
        ("CHH", 42),
        ("Closed Hat", 42),
        ("closed hi-hat", 42),
        ("Closed HH", 42),
        ("Open Hat", 46),
        ("open hi-hat", 46),
        ("OHH", 46),
        ("Hat Open", 46),
        ("HH open", 46),
        ("Pedal Hat", 44),
        ("pedal hh", 44),
        ("Hat Pedal", 44),
        ("hi-hat pedal", 44),
        ("hat", 42),
        ("hats", 39),
        ("High Tom", 50),
        ("Hi Tom", 50),
        ("Tom 1", 50),
        ("tom1", 39),
        ("Tom Hi", 50),
        ("Mid Tom", 47),
        ("Tom", 47),
        ("tom 2", 47),
        ("Low Tom", 45),
        ("Floor Tom", 45),
        ("Tom 3", 45),
        ("tom low", 45),
        ("Crash", 49),
        ("Crash 2", 49),
        ("China", 49),
        ("Splash", 49),
        ("Ride", 51),
        ("Ride Bell", 51),
        ("bell", 51),
        ("Cowbell", 39),
        ("Tambourine", 39),
        ("Shaker", 39),
        ("", 39),
        ("   ", 39),
        ("drum_hitnormal", 39),
        ("normal/hitclap", 39),
        ("soft_hitwhistle", 39),
        ("Kick/Snare", 36),
        ("snare_rim", 37),
        ("SNARE RIM", 37),
        ("Tom-Tom", 47),
        ("hi_tom", 50),
        ("floor_tom", 45),
        ("kickdrum", 39),
        ("kick-drum", 36),
        ("BD2", 39),
        ("sd1", 39),
        ("ride cymbal", 51),
        ("crash cymbal", 49),
        ("hi-hat open", 46),
        ("closed", 39),
        ("open", 39),
        ("pedal", 39),
        ("Tom High", 50),
        ("tom hi", 50),
        ("tom floor", 45),
        ("mid", 39),
        ("Mid-Tom", 47),
        ("highhat", 39),
        ("hh closed", 42),
        ("hh pedal", 44),
        ("rim/clap", 37),
        ("x", 39),
        ("Stick", 39),
        ("cross\tstick", 37),
        ("side\u{a0}stick", 37),
        ("Kick\nHat", 36),
        ("\u{dc}berKick", 39),
        ("kick!", 36),
        ("(snare)", 38),
        ("[hat]", 42),
    ];
    const ROWS: [(&str, Option<u8>, u8); 5] = [
        ("Kick", Some(40), 40),
        ("Kick", Some(128), 36),
        ("Snare", None, 38),
        ("Ride", Some(0), 0),
        ("Ride", Some(127), 127),
    ];
    const LATENCY: [(u32, u32, &str); 7] = [
        (512, 48000, "10.7 ms"),
        (256, 44100, "5.8 ms"),
        (16, 48000, "0.7 ms"),
        (0, 0, "10.7 ms"),
        (1024, 96000, "10.7 ms"),
        (128, 4000, "16.0 ms"),
        (480, 48000, "10.0 ms"),
    ];
    const LABELS: [(Option<u8>, &str); 10] = [
        (Some(0), "C-2 (0)"),
        (Some(1), "C#-2 (1)"),
        (Some(11), "B-2 (11)"),
        (Some(12), "C-1 (12)"),
        (Some(35), "B0 (35)"),
        (Some(36), "C1 (36)"),
        (Some(60), "C3 (60)"),
        (Some(69), "A3 (69)"),
        (Some(127), "G8 (127)"),
        (None, "Unassigned"),
    ];
    const CHOKES: [(Option<u8>, &str); 5] = [
        (None, "None"),
        (Some(0), "None"),
        (Some(1), "A"),
        (Some(2), "B"),
        (Some(3), "None"),
    ];

    #[test]
    fn drum_helpers_match_the_js() {
        for (name, want) in NOTES {
            assert_eq!(drum_row_to_midi_note(name, None), want, "{name:?}");
        }
        for (name, note, want) in ROWS {
            assert_eq!(drum_row_to_midi_note(name, note), want, "{name:?} {note:?}");
        }
        for (frames, rate, want) in LATENCY {
            assert_eq!(format_host_latency(frames, rate), want, "{frames} {rate}");
        }
        for (note, want) in LABELS {
            assert_eq!(format_midi_note_label(note), want, "{note:?}");
        }
        for (group, want) in CHOKES {
            assert_eq!(format_choke_group(group), want, "{group:?}");
        }
        let names = ["Full kit, all 12 samples", "GGD Matt Garstka", "SD3 Default", "General MIDI", "Invasion", "Superior Drummer", "Yoge Expanded Kit"];
        assert_eq!(group_drum_presets(&names), (vec!["Full kit, all 12 samples", "General MIDI", "Yoge Expanded Kit"], vec!["GGD Matt Garstka", "SD3 Default", "Invasion", "Superior Drummer"]));
    }

    #[test]
    fn same_drum_vst_matches_uid_or_path() {
        assert!(is_same_drum_vst("uid-ggd", "/p/ggd.vst3", "uid-ggd", "/other.vst3"));
        assert!(is_same_drum_vst("", "/p/ggd.vst3", "", "/p/ggd.vst3"));
        assert!(!is_same_drum_vst("uid-ggd", "/p/ggd.vst3", "uid-sd3", "/p/sd3.vst3"));
        assert!(!is_same_drum_vst("", "", "", ""));
    }
}
