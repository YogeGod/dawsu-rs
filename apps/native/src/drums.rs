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

use crate::theme::RADIUS_SMALL;
use dawsu_application::{
    Application,
    drum_view::{DrumMapAction, DrumView, DrumViewSnapshot},
    view::SceneSnapshot,
};
use eframe::egui::{self, RichText};
use std::path::{Path, PathBuf};

/// One scanned VST3 instrument in the slot's list.
#[derive(Clone, Debug)]
pub(crate) struct Choice {
    pub(crate) name: String,
    pub(crate) vendor: String,
    pub(crate) path: PathBuf,
    pub(crate) uid: String,
}

/// What the Drums view holds between frames: its windows, the scanned instruments, and the
/// Cubase 2-pane Drum Map Setup state.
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
    /// The list that `force_open_picker` opened still shows, so the slot stays drawn under it.
    held_open: bool,
    /// This pass opened the list for `force_open_picker`; the ribbon clears the request when the
    /// pass is kept (a discarded pass is drawn again).
    pub(crate) opened_picker: bool,
    plugins: Option<Vec<Choice>>,
    sidecar: bool,
    pub(crate) scanning: bool,
    pub(crate) setup_ui: crate::drum_setup::SetupState,
    /// Interactive "Rebuild from instrument" checklist modal state.
    pub(crate) rebuild: crate::drum_rebuild_dialog::RebuildDialogState,
    /// Hoisted "Make hitsound pack from kit" modal state (reachable from Drum Map Setup, `Kit ▾`, and `Ctrl+K`).
    pub pack: Option<crate::drum_setup::drum_setup_presets::vst3_pack_dialog::PackDialog>,
    /// True while a hitsound pack render launched outside Drum Map Setup is running.
    standalone_pack_job: bool,
    /// The VST3 the instrument slot or Drum Map Setup's Output asked to load.
    pub(crate) load: DrumVstLoad,
}

/// What every drum instrument picker calls the lanes' own samples playing (no VST3 instrument):
/// one name in the instrument slot, Drum Map Setup's Output and VST3 Settings & State (Q-REV-4).
pub(crate) const LANE_SAMPLES: &str = "Lane samples";

/// The one way the three drum instrument pickers load a VST3 (Q-REV-4): on the worker, never on
/// the UI thread; `poll` takes the result in.
#[derive(Default)]
pub(crate) struct DrumVstLoad {
    /// The load's generation and, for the instrument slot, the instrument to build the drum map from.
    pending: Option<(u64, Option<String>)>,
}

impl DrumVstLoad {
    pub(crate) fn start(&mut self, app: &mut Application, path: PathBuf, uid: Option<String>, build_from: Option<String>) {
        let generation = app.spawn_load_drum_vst(path, uid.filter(|u| !u.is_empty()));
        self.pending = Some((generation, build_from));
    }

    pub(crate) fn is_running(&self) -> bool {
        self.pending.is_some()
    }

    /// The finished load's outcome, once: the drum rows take the new instrument and, when asked,
    /// the drum map is built from it. `None` while it loads or when nothing was asked.
    pub(crate) fn poll(&mut self, app: &mut Application, drums: &mut DrumView) -> Option<Result<(), String>> {
        let (generation, _) = self.pending.as_ref()?;
        let result = app.poll_drum_vst_load(*generation)?;
        let (_, build_from) = self.pending.take()?;
        // A newer load (another picker, or a session restore) took over: that one reports.
        if result.as_ref().is_err_and(|e| e.ends_with("superseded.") || e.ends_with("cancelled.")) {
            return None;
        }
        if let Err(error) = result {
            return Some(Err(format!("Load VST3 instrument: {error}")));
        }
        drums.sync_app(app);
        let (Some(name), Some(map)) = (build_from, app.document().map(|d| d.path.clone())) else {
            return Some(Ok(()));
        };
        Some(match drums.build_from_instrument(app, &map, Some(&name), false, None, false) {
            Ok(summary) => {
                crate::toasts::show(crate::toasts::Input {
                    tone: "success",
                    title: format!("Built {} drum map", summary.kit_name),
                    body: format!("{} kit pieces mapped to MIDI.", summary.row_count),
                    ..Default::default()
                });
                Ok(())
            }
            // UX review L1: this error was dropped.
            Err(error) => Err(format!("Build the drum map from {name}: {error}")),
        })
    }
}

impl DrumUi {
    /// The instrument list is asked to open (PR #174) or still shows from that ask: the slot is
    /// drawn even with no drum map and no VST3.
    pub(crate) fn picker_wanted(&self) -> bool {
        self.force_open_picker || self.held_open
    }

    /// The toolbar's `…` menu is closed: a list it held is closed too.
    pub(crate) fn menu_closed(&mut self) {
        self.held_open = false;
    }

    /// A drum window is open: the timeline's keys wait (Tauri `setModalOpen("drum-studio")`).
    pub fn modal(&self) -> bool {
        self.setup || self.editor || self.rebuild.is_open() || self.pack.is_some()
    }

    /// Clears map-scoped VST3 modals when the open difficulty changes or closes.
    pub fn clear_for_map_change(&mut self, app: &mut Application) {
        if self.pack.take().is_some() {
            app.cancel_vst3_pack_preview();
        }
        self.rebuild.close();
    }

    /// Opens "Make hitsound pack from kit" when a Drum VST3 is loaded, initializing `drums` if
    /// Drums view has never been opened yet.
    pub fn open_pack_dialog(&mut self, app: &mut Application, drums: &mut DrumView) {
        if !prepare_drum_vst_modal(app, drums, "making a hitsound pack") {
            return;
        }
        self.pack = crate::drum_setup::drum_setup_presets::vst3_pack_dialog::PackDialog::open(app, drums);
        if self.pack.is_none() {
            toast_need_drum_vst(app, "making a hitsound pack");
        }
    }

    /// Opens "Rebuild from instrument" when a Drum VST3 is loaded, initializing `drums` if Drums
    /// view has never been opened yet.
    pub fn open_rebuild_dialog(&mut self, app: &mut Application, drums: &mut DrumView) {
        if !prepare_drum_vst_modal(app, drums, "rebuilding the drum map") {
            return;
        }
        self.rebuild.open(app, drums);
    }

    pub(crate) fn scanned_plugins(&self) -> &[Choice] {
        self.plugins.as_deref().unwrap_or(&[])
    }
}

pub(crate) fn report(app: &mut Application, result: Result<(), String>) {
    if let Err(error) = result {
        app.set_error(Some(error));
    }
}

fn toast_need_drum_vst(app: &mut Application, action: &str) {
    app.set_status("Load a Drum VST3 instrument first.".to_string());
    crate::toasts::show(crate::toasts::Input {
        tone: "warning",
        title: "Load a Drum VST3 instrument first".into(),
        body: format!("Pick a Drum VST3 in Drums mode before {action}."),
        ..Default::default()
    });
}

fn prepare_drum_vst_modal(app: &mut Application, drums: &mut DrumView, action: &str) -> bool {
    let Some(map) = app.document().map(|d| d.path.clone()) else {
        return false;
    };
    if app.drum_vst().is_none() {
        toast_need_drum_vst(app, action);
        return false;
    }
    if let Err(err) = drums.ensure_initialized(app, &map) {
        app.set_error(Some(err));
        return false;
    }
    true
}

/// Reads the VST3 scan: the running scan's result, or the plug-ins the last scan cached.
pub(crate) fn poll_scan(app: &mut Application, state: &mut DrumUi) {
    let Some(result) = app.poll_vst3_scan() else { return };
    state.scanning = false;
    match result {
        Ok(found) => {
            state.sidecar = found.sidecar_available;
            let mut choices: Vec<Choice> =
                found.plugins.into_iter().filter(|p| p.is_instrument).map(|p| Choice { name: p.name, vendor: p.vendor, uid: p.uid, path: p.path }).collect();
            choices.sort_by_key(|c| c.name.to_lowercase());
            state.plugins = Some(choices);
        }
        Err(error) => {
            state.plugins = Some(Vec::new());
            app.set_error(Some(format!("Scan VST3: {error}")));
        }
    }
}

pub(crate) fn set_view(app: &mut Application, drums: &mut DrumView, on: bool) {
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    let result = drums.open_or_toggle_and_sync(app, &map, None, on);
    report(app, result);
}

pub(crate) fn act(app: &mut Application, drums: &mut DrumView, action: DrumMapAction) {
    let Some(map) = app.document().map(|d| d.path.clone()) else { return };
    let result = drums.apply_action_and_sync(app, &map, action);
    report(app, result);
}

/// Conditional Drum VST3 instrument slot + Edit instrument icon in its own well, rendered at the
/// start of the scrollable center ribbon strip so pinned Left Modes stays compact in Drums mode.
pub fn drum_instrument_well(
    ui: &mut egui::Ui,
    app: &mut Application,
    drums: &mut DrumView,
    view: Option<&DrumViewSnapshot>,
    state: &mut DrumUi,
    keys: bool,
) -> bool {
    let enabled = view.is_some_and(|v| v.enabled);
    let live = app
        .drum_vst()
        .map(|v| (v.plugin_name.clone(), v.plugin_uid.clone().unwrap_or_default(), v.plugin_path.clone(), v.is_enabled(), v.routed_notes().len()));
    if !keys && (enabled || live.is_some() || state.picker_wanted()) {
        crate::chrome::well(ui, 32.0, |ui| instrument_slot(ui, app, drums, live, state));
        true
    } else {
        false
    }
}

/// True when a drum VST3 choice matches the already-loaded instrument by UID or path (PR #172).
pub(crate) fn is_same_drum_vst(loaded_uid: &str, loaded_path: &str, choice_uid: &str, choice_path: &str) -> bool {
    (!loaded_uid.is_empty() && !choice_uid.is_empty() && loaded_uid == choice_uid)
        || (!loaded_path.is_empty() && !choice_path.is_empty() && loaded_path == choice_path)
}

/// The drum instrument slot: the piano button names what plays the kit and opens the list (the
/// built-in kits, the scanned VST3 instruments, Scan, Drum Map…); the Edit instrument icon beside
/// it opens the loaded VST3's own window.
/// Opens the submenu that the next `SubMenuButton` on `ui` shows (egui has no call for it: the
/// parent menu's state names its open item, and that item's own state must be current).
fn open_submenu(ui: &egui::Ui) {
    use egui::containers::menu::{MenuState, SubMenu};
    let id = SubMenu::id_from_widget_id(ui.next_auto_id());
    MenuState::mark_shown(ui.ctx(), id);
    MenuState::from_ui(ui, |state, _| state.open_item = Some(id));
}

fn instrument_slot(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, live: Option<(String, String, String, bool, usize)>, state: &mut DrumUi) {
    let active = live.as_ref().filter(|l| l.3);
    let name = active.map_or(LANE_SAMPLES.to_string(), |l| l.0.clone());
    // Tauri's instrument chip: the piano icon and the name in 12 px semibold accent, cut at about
    // 140 px, then ▾; lit while an instrument plays the kit.
    let p = crate::theme::palette();
    let short = if name.chars().count() > 18 { format!("{}…", name.chars().take(17).collect::<String>()) } else { name.clone() };
    let ink = if active.is_some() { crate::ribbon::active_face(&p).2 } else { p.text };
    let text = (egui::RichText::new(&short).size(12.0).color(ink), crate::controls::arrow(crate::controls::Way::Down, ink));
    let button = match crate::chrome::icon(ui.ctx(), "Piano") {
        Some(t) => egui::Button::new((egui::Image::new((t.id(), egui::vec2(13.0, 13.0))).tint(ink), text)),
        None => egui::Button::new(text),
    };
    let button = crate::controls::lit(button, active.is_some()).corner_radius(RADIUS_SMALL).min_size(egui::vec2(0.0, 26.0));
    let stay = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    let force = state.force_open_picker;
    let list = |ui: &mut egui::Ui| {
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
        // The lanes' own samples play: the loaded VST3 is switched off, not unloaded. (UX review M7:
        // "Custom Multi-Sampler" was the same thing under a second name and is gone.)
        if ui.add(egui::Button::selectable(active.is_none(), LANE_SAMPLES)).clicked() {
            if live.is_some() {
                app.set_drum_vst_enabled(false);
            }
            ui.close();
        }
        ui.label(RichText::new("VST3 instruments").strong().small());
        let plugins = state.plugins.clone().unwrap_or_default();
        if plugins.is_empty() {
            ui.label(RichText::new(if state.scanning { "Scanning…" } else { "None found: Scan VST3" }).weak());
        }
        let query = if plugins.is_empty() { String::new() } else { crate::list_filter::bar(ui, "drum-instruments-filter", "Type to filter instruments…") };
        let label_of = |c: &Choice| if c.vendor.is_empty() { c.name.clone() } else { format!("{} · {}", c.name, c.vendor) };
        let matches = crate::list_filter::filter_indices(&plugins, &query, label_of);
        // A long list scrolls, so Scan, Drum Map and Bounce stay at the bottom edge (as in Tauri).
        egui::ScrollArea::vertical().id_salt("drum-instruments").max_height(320.0).show(ui, |ui| {
            if !plugins.is_empty() && matches.is_empty() {
                crate::list_filter::empty_notice(ui, &query);
            }
            let vst3_ready = state.plugins.is_none() || state.sidecar;
            for idx in matches {
                let choice = &plugins[idx];
                let choice_path = choice.path.to_string_lossy();
                let on = active.is_some_and(|l| is_same_drum_vst(&l.1, &l.2, &choice.uid, &choice_path));
                let label = label_of(choice);
                if crate::controls::add_enabled(ui, vst3_ready, egui::Button::selectable(on, label)).on_disabled_hover_text("VST3 host unavailable").clicked() {
                    let same = live.as_ref().is_some_and(|l| is_same_drum_vst(&l.1, &l.2, &choice.uid, &choice_path));
                    if same {
                        app.set_drum_vst_enabled(true);
                    } else {
                        // Loads on the worker; `windows` takes the result in and builds the drum map.
                        state.load.start(app, choice.path.clone(), Some(choice.uid.clone()), Some(choice.name.clone()));
                    }
                    ui.close();
                }
            }
        });
        ui.separator();
        // Clicking Scan VST3 keeps the popover open (PR #172).
        if crate::controls::add_enabled(ui, !state.scanning, egui::Button::new(if state.scanning { "Scanning…" } else { "Scan VST3" }))
            .on_disabled_hover_text("VST3 scan already in progress")
            .clicked()
        {
            app.spawn_vst3_scan(false);
            state.scanning = true;
        }
        crate::menus::free_plugins::button(ui);
        if crate::controls::add_enabled(ui, live.is_some(), egui::Button::new("Rebuild from instrument"))
            .on_hover_text("Rebuild rows and MIDI notes from the loaded drum VST3")
            .on_disabled_hover_text("Load a Drum VST3 instrument first.")
            .clicked()
        {
            state.open_rebuild_dialog(app, drums);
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
    };
    // Inside the toolbar's `…` menu (a narrow window) a nested menu only opens as a submenu.
    let menu = if egui::containers::menu::is_in_menu(ui) {
        if force {
            open_submenu(ui);
        }
        egui::containers::menu::SubMenuButton::from_button(button).config(stay).ui(ui, list)
    } else {
        let menu = egui::containers::menu::MenuButton::from_button(button).config(stay).ui(ui, list);
        if force {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&menu.0));
        }
        menu
    };
    crate::controls::named_list(ui, &menu.0, &short);
    if active.is_some() {
        crate::controls::focus_ring(ui, menu.0.rect, &menu.0);
    }
    // The ribbon clears the request once a kept pass opened the list (see `opened_picker`).
    state.opened_picker |= force;
    state.held_open = force || menu.1.is_some();
    let title = match &live {
        Some((plugin, _, _, true, lanes)) => format!("Drum instrument: {plugin} plays {lanes} lanes. Click to choose another"),
        _ => "Drum instrument: the lanes' samples play. Click to choose a VST3 instrument".to_string(),
    };
    menu.0.on_hover_text(title);
    let loaded = live.as_ref().map(|l| l.0.clone());
    let edit = crate::controls::enabled_ui(ui, loaded.is_some(), |ui| {
        crate::chrome::icon_button(ui, "EditInstrument", egui::vec2(31.0, 26.0), 13.0, egui::Color32::TRANSPARENT, p.selected, false, p.text)
    })
    .inner;
    let edit = edit
        .on_hover_ui(|ui| {
            if let Some(name) = loaded.as_deref() {
                ui.label(format!("Open {name}'s window"));
            }
        })
        .on_disabled_hover_text("Load a VST3 instrument first.");
    if edit.clicked() {
        let result = app.open_drum_vst_editor();
        report(app, result);
    }
}

/// Drum Map Setup and the Drum Map Editor, when open.
pub fn windows(
    ctx: &egui::Context,
    app: &mut Application,
    drums: &mut DrumView,
    view: Option<&DrumViewSnapshot>,
    scene: Option<&SceneSnapshot>,
    state: &mut DrumUi,
) {
    if let Some(result) = state.load.poll(app, drums) {
        report(app, result);
    }
    if state.load.is_running() {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    let rebuild_was_open = state.rebuild.is_open();
    let pack_was_open = state.pack.is_some();
    crate::drum_setup::show_setup_window(ctx, app, drums, view, scene, state);
    if let Some(view) = view {
        if state.editor {
            let mut editor = true;
            let mut spec = crate::chrome::ModalSpec::new("drum-map-editor", "Drum Map Editor", 720.0);
            spec.max_height = 640.0;
            spec.close_on_escape = !rebuild_was_open && !pack_was_open;
            spec.close_on_backdrop = !rebuild_was_open && !pack_was_open;
            let mut open_rebuild = false;
            crate::chrome::modal_frame(ctx, spec, &mut editor, |m| {
                m.body(|ui| {
                    if map_editor(ui, app, drums, view) {
                        open_rebuild = true;
                    }
                });
                let mut close_now = false;
                m.footer(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if crate::chrome::secondary_button(ui, "Done", true).clicked() {
                            close_now = true;
                        }
                    });
                });
                if close_now {
                    m.close();
                }
            });
            state.editor = editor || rebuild_was_open || pack_was_open;
            if open_rebuild {
                state.rebuild.open(app, drums);
            }
        }
    } else {
        state.editor = false;
    }
    let was_running_preset_job = app.sample_preset_job_running();
    if let Some(status) = crate::drum_setup::drum_setup_presets::show_pack_dialog(ctx, app, drums, &mut state.pack) {
        if state.setup {
            state.setup_ui.presets.status = Some(status);
        } else {
            match status {
                Ok(msg) => {
                    app.set_status(msg.clone());
                    crate::toasts::show(crate::toasts::Input { tone: "success", title: "Hitsound pack".into(), body: msg, ..Default::default() });
                }
                Err(err) => app.set_error(Some(err)),
            }
        }
    }
    if state.setup {
        state.standalone_pack_job = false;
    } else {
        if !was_running_preset_job && app.sample_preset_job_running() {
            state.standalone_pack_job = true;
        }
        if state.standalone_pack_job {
            if let Some(result) = app.take_sample_preset_result() {
                state.standalone_pack_job = false;
                match result {
                    Ok(msg) => {
                        app.set_status(msg.clone());
                        crate::toasts::show(crate::toasts::Input { tone: "success", title: "Hitsound pack ready".into(), body: msg, ..Default::default() });
                    }
                    Err(err) => app.set_error(Some(err)),
                }
            } else if app.sample_preset_job_running() {
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            } else {
                state.standalone_pack_job = false;
            }
        }
    }
    crate::drum_rebuild_dialog::show(ctx, app, drums, &mut state.rebuild);
}

fn preset_picker(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, view: &DrumViewSnapshot, grouped: bool) {
    let custom = !view.presets.contains(&view.name.as_str());
    let shown = if custom { format!("{} (custom file)", view.name) } else { view.name.clone() };
    crate::controls::combo(("drum-preset", grouped)).selected_text(shown).width(300.0).show_ui(ui, |ui| {
        let query =
            if view.presets.len() > 4 { crate::list_filter::chip(ui, ("drum-preset-filter", grouped), "Type to filter presets…") } else { String::new() };
        let groups = if grouped {
            let (free, pro) = group_drum_presets(&view.presets);
            vec![("Free & Standard", free), ("GGD & Pro", pro)]
        } else {
            vec![("", view.presets.clone())]
        };
        let mut total_shown = 0usize;
        for (title, presets) in groups {
            let matches = crate::list_filter::filter_indices(&presets, &query, |name| (*name).to_string());
            if matches.is_empty() {
                continue;
            }
            if !title.is_empty() {
                ui.label(RichText::new(title).weak().small());
            }
            for idx in matches {
                let name = presets[idx];
                total_shown += 1;
                if ui.selectable_label(name == view.name, name).clicked() && name != view.name {
                    act(app, drums, DrumMapAction::LoadBuiltin { name: name.to_string() });
                }
            }
        }
        if total_shown == 0 && !query.is_empty() {
            crate::list_filter::empty_notice(ui, &query);
        }
    });
}

/// MIDI notes, choke groups, presets and .dawsudrum files (the Tauri Drum Map Editor).
/// Returns `true` when the user clicked "Rebuild from instrument".
fn map_editor(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView, view: &DrumViewSnapshot) -> bool {
    let map = app.document().map(|d| d.path.clone());
    let mut open_rebuild = false;
    ui.horizontal_wrapped(|ui| {
        preset_picker(ui, app, drums, view, true);
        let can_rebuild = app.drum_vst().is_some();
        if crate::controls::add_enabled(ui, can_rebuild, egui::Button::new("Rebuild from instrument"))
            .on_hover_text(if can_rebuild { "Rebuild rows and MIDI notes from the loaded drum VST3" } else { "Load a Drum VST3 instrument first" })
            .clicked()
        {
            open_rebuild = true;
        }
        if ui.button("Import…").clicked()
            && let Some(map) = &map
            && let Some(file) = rfd::FileDialog::new().set_title("Import drum map").add_filter("Drum maps", &["dawsudrum", "drm", "nka"]).pick_file()
        {
            // Read on the worker; `drum_setup_presets::poll_import` takes it in.
            let result = drums.request_import(app, map, &file, false);
            report(app, result);
        }
        if ui.button("Save .dawsudrum…").clicked() {
            let result = export(app, drums, &view.name);
            report(app, result);
        }
    });
    ui.label(RichText::new("Test plays nothing? Set your drum plug-in's note mapping to General MIDI.").weak().small());
    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
        egui::Grid::new("drum-editor").striped(true).num_columns(4).show(ui, |ui| {
            for row in &view.rows {
                ui.label(&row.name);
                ui.label(format_midi_note_label(row.midi_note));
                // UX review M4: Test plays through the drum VST3 only, and only a drum with a MIDI note.
                let why_not = if app.drum_vst().is_none() {
                    Some("Load a Drum VST3 instrument first")
                } else if row.midi_note.is_none() {
                    Some("Give this drum a MIDI note first")
                } else {
                    None
                };
                let test = crate::controls::add_enabled(ui, why_not.is_none(), egui::Button::new("▶ Test"))
                    .on_hover_text("Play this drum's MIDI note on the drum VST3");
                if test.on_disabled_hover_text(why_not.unwrap_or_default()).clicked()
                    && let Some(vst) = app.drum_vst()
                    && let Some(note) = row.midi_note
                {
                    let strength = drums.active_map(app).and_then(|map| map.rows.get(row.index)).and_then(|r| r.strength).unwrap_or(100);
                    vst.preview(note, strength);
                }
                crate::controls::combo(("drum-choke", row.index)).selected_text(format_choke_group(row.choke_group)).show_ui(ui, |ui| {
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
    open_rebuild
}

/// Saves the active drum map as a .dawsudrum file, as the Tauri `export_dawsudrum` action does.
fn export(app: &Application, drums: &DrumView, suggested_name: &str) -> Result<(), String> {
    let Some(path) = rfd::FileDialog::new()
        .set_title("Save drum map")
        .set_file_name(format!("{suggested_name}.dawsudrum"))
        .add_filter("dawsu! drum map", &["dawsudrum"])
        .save_file()
    else {
        return Ok(());
    };
    drums.export_active_to_path(app, Path::new(&path))?;
    // Tauri `DrumStudioHost`'s toast for a saved map.
    crate::toasts::show(crate::toasts::Input {
        tone: "success",
        title: "Saved drum map".into(),
        body: dawsu_foundation::display_path(&path),
        ..Default::default()
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::lanes::{HeaderRow, OtherLanes};
    use crate::timeline::{Lanes, drum_lanes_of, lanes_of};
    use dawsu_application::{PointerPhase, view::snapshot_scene};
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
        let scene = snapshot_scene(app, true).unwrap();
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
        // The "Other lanes in this map" label row stands for no drum row.
        let drum_headers: Vec<&HeaderRow> = lanes.header.iter().filter(|h| !matches!(h, HeaderRow::Divider)).collect();
        let names: Vec<String> = drum_headers
            .iter()
            .map(|h| match h {
                HeaderRow::Lane(i) => lanes.rows[*i].name.clone(),
                HeaderRow::Drum { name, .. } => name.clone(),
                HeaderRow::Folder { .. } | HeaderRow::Divider | HeaderRow::Piece(_) => panic!("no folders in the Drums view"),
            })
            .collect();
        let want: Vec<String> =
            rows.iter().map(|r| r.name.clone().unwrap_or_else(|| lanes.rows.iter().find(|l| Some(l.scene_row) == r.row).unwrap().name.clone())).collect();
        assert_eq!(names, want);
        let hits_of = |row: usize| plain.rows.iter().find(|r| r.scene_row == row).map_or(0, |r| r.hits_ms.len());
        let mut shown_hits = 0;
        for (header, drum) in drum_headers.iter().zip(&rows) {
            if let HeaderRow::Lane(i) = header {
                let members = if drum.rows.is_empty() { vec![drum.row.unwrap()] } else { drum.rows.clone() };
                assert_eq!(lanes.rows[*i].hits_ms.len(), members.iter().map(|&m| hits_of(m)).sum::<usize>(), "{:?}", drum.name);
                shown_hits += lanes.rows[*i].hits_ms.len();
            }
        }
        assert!(shown_hits > 0, "the drum rows carry the map's hits");
    }

    /// A Drums view lane shows its drum row's own color, else the standard color of the row's
    /// instrument kind: the osu! lane color does not show there (owner decision R-DRUM-KIT-COLORS-r3).
    #[test]
    fn a_drum_lane_shows_its_rows_color_then_the_standard_color() {
        let (_scratch, mut app) = open("native-drum-colors");
        let mut drums = DrumView::for_editor();
        load_kit(&mut app, &mut drums);
        let (lanes, rows) = shown(&app, &drums);
        let drum = rows.unwrap().into_iter().find(|r| r.row.is_some() && r.drum_row_index.is_some()).expect("a drum row with a lane");
        let lane_of = |lanes: &Lanes| lanes.rows.iter().find(|l| Some(&l.name) == drum.name.as_ref()).cloned().expect("the drum row's lane");
        let lane = lane_of(&lanes);
        assert_eq!(lane.colour, drum.standard_color, "no color set: the kind's standard color");

        app.set_lanes_color(&lane.member_colour_keys, Some("#010203")).unwrap();
        assert_eq!(lane_of(&shown(&app, &drums).0).colour, drum.standard_color, "an osu! lane color does not show on the drum lane");

        let map = app.document().unwrap().path.clone();
        let row_index = drum.drum_row_index.unwrap();
        drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetRowColor { row_index, color: Some("#abcdef".into()) }).unwrap();
        assert_eq!(lane_of(&shown(&app, &drums).0).colour.as_deref(), Some("#abcdef"), "the instrument's own color shows");

        drums.apply_action_and_sync(&mut app, &map, DrumMapAction::SetRowColor { row_index, color: None }).unwrap();
        assert_eq!(lane_of(&shown(&app, &drums).0).colour, drum.standard_color, "Reset: the kind's standard color, not the osu! lane color");
    }

    #[test]
    fn kit_only_and_a_folded_group_hide_the_lanes_outside_the_kit() {
        let (_scratch, mut app) = open("native-drum-other-lanes");
        let mut drums = DrumView::for_editor();
        load_kit(&mut app, &mut drums);
        let mut rows: Vec<_> = shown(&app, &drums).1.expect("the kit is on").into_iter().filter(|r| r.row.is_some()).take(3).collect();
        assert_eq!(rows.len(), 3);
        for row in &mut rows[1..] {
            row.drum_row_index = None;
        }
        let scene = snapshot_scene(&app, true).unwrap();
        let all = drum_lanes_of(&scene, &rows);
        assert_eq!((all.header.len(), all.others), (4, OtherLanes { count: 2, folded: false }), "one drum, the group's label and its two lanes");
        let kit = crate::popovers::LaneOptions { kit_only: true, ..Default::default() };
        assert_eq!(crate::timeline::drum_lanes_with(&scene, &rows, &kit).header.len(), 1, "Kit only leaves the drum");

        let mut layout = app.document().unwrap().lane_layout().cloned().unwrap_or_default();
        layout.collapsed_folders.insert(crate::lanes::OTHER_LANES_FOLDER.into());
        app.set_lane_layout(layout).unwrap();
        let folded = drum_lanes_of(&snapshot_scene(&app, true).unwrap(), &rows);
        assert_eq!((folded.header.len(), folded.rows.len(), folded.others), (2, 3, OtherLanes { count: 2, folded: true }), "folded, the label stays");
    }

    #[test]
    fn drum_rows_expose_can_replace_for_non_slider_lanes_only() {
        let (_scratch, mut app) = open("native-drum-can-replace");
        let mut drums = DrumView::for_editor();
        load_kit(&mut app, &mut drums);
        let (lanes, _) = shown(&app, &drums);
        assert!(!lanes.rows.is_empty());
        assert!(lanes.rows.iter().all(|r| r.can_replace), "standard and custom drum rows must be replaceable");

        // A drum row whose member list includes a slider-body lane must stay non-replaceable.
        let mut scene = snapshot_scene(&app, true).unwrap();
        let primary = lanes.rows[0].scene_row;
        let slider_idx = (0..scene.lanes.len()).find(|&i| i != primary).expect("a second scene lane");
        scene.lanes[slider_idx].can_replace = false;
        let mixed = vec![dawsu_application::drum_view::DrumRowSnapshot {
            drum_row_index: Some(0),
            midi_note: Some(36),
            name: Some("Kick".into()),
            row: Some(primary),
            rows: vec![primary, slider_idx],
            color: None,
            standard_color: None,
            piece: None,
            strength: None,
        }];
        let mixed_lanes = drum_lanes_of(&scene, &mixed);
        assert!(!mixed_lanes.rows[0].can_replace, "merged drum row with a slider-body lane must not be replaceable");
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
        let visible: Vec<usize> = lanes
            .header
            .iter()
            .filter_map(|h| match h {
                HeaderRow::Lane(i) => Some(lanes.rows[*i].scene_row),
                _ => None,
            })
            .collect();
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
            let scene = snapshot_scene(app, true).unwrap();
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
    const ROWS: [(&str, Option<u8>, u8); 5] =
        [("Kick", Some(40), 40), ("Kick", Some(128), 36), ("Snare", None, 38), ("Ride", Some(0), 0), ("Ride", Some(127), 127)];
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
    const CHOKES: [(Option<u8>, &str); 5] = [(None, "None"), (Some(0), "None"), (Some(1), "A"), (Some(2), "B"), (Some(3), "None")];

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
        assert_eq!(
            group_drum_presets(&names),
            (vec!["Full kit, all 12 samples", "General MIDI", "Yoge Expanded Kit"], vec!["GGD Matt Garstka", "SD3 Default", "Invasion", "Superior Drummer"])
        );
    }

    #[test]
    fn same_drum_vst_matches_uid_or_path() {
        assert!(is_same_drum_vst("uid-ggd", "/p/ggd.vst3", "uid-ggd", "/other.vst3"));
        assert!(is_same_drum_vst("", "/p/ggd.vst3", "", "/p/ggd.vst3"));
        assert!(!is_same_drum_vst("uid-ggd", "/p/ggd.vst3", "uid-sd3", "/p/sd3.vst3"));
        assert!(!is_same_drum_vst("", "", "", ""));
    }

    type Harness = egui_kittest::Harness<'static, crate::Native>;

    /// A copied map in Drums mode, with its first jobs settled.
    fn drums_mode(scratch: &Scratch, file_name: &str) -> Harness {
        use crate::smoke_tests::{build_harness, copy_fixture_map, open_copied_map, settle_jobs};
        use egui_kittest::kittest::Queryable;
        let map_path = copy_fixture_map(scratch, "synthetic/custom-samples-and-edges.osu", file_name);
        let mut harness = build_harness(scratch);
        open_copied_map(&mut harness, map_path);
        harness.get_by_label("Drums").click();
        harness.run_steps(3);
        settle_jobs(&mut harness, "after entering Drums mode");
        assert!(harness.state().drum_view.as_ref().is_some_and(|v| v.enabled));
        harness
    }

    /// UX review M4: with no drum VST3 loaded, Test plays nothing, so it is off (with the reason
    /// on hover) instead of a button that does nothing.
    #[test]
    fn kittest_test_is_off_without_a_drum_vst() {
        use egui_kittest::kittest::{NodeT, Queryable};
        let scratch = Scratch::new("kittest-drum-editor-test-off");
        let mut harness = drums_mode(&scratch, "dawsu! - Test Off (Tests) [Test].osu");
        harness.state_mut().drum_ui.editor = true;
        harness.run_steps(3);
        let tests: Vec<_> = harness.query_all_by_label("▶ Test").collect();
        assert!(!tests.is_empty(), "the Drum Map Editor lists its rows");
        assert!(tests.iter().all(|t| t.accesskit_node().is_disabled()), "Test is off without a drum VST3");
    }

    /// UX review M7 and Q-REV-4: the instrument slot names the off state as Drum Map Setup's
    /// Output does, and lists it once ("Custom Multi-Sampler" played the same samples).
    #[test]
    fn kittest_the_slot_names_the_lane_samples_once() {
        use egui_kittest::kittest::Queryable;
        let scratch = Scratch::new("kittest-drum-slot-lane-samples");
        let mut harness = drums_mode(&scratch, "dawsu! - Lane Samples (Tests) [Test].osu");
        harness.get_by_label_contains(&format!("{LANE_SAMPLES} ▾")).click();
        harness.run_steps(3);
        assert!(harness.query_by_label("Custom Multi-Sampler").is_none(), "no second name for the lane samples");
        assert!(harness.query_by_label("dawsu! Stock Kit").is_none());
        assert_eq!(harness.query_all_by_label(LANE_SAMPLES).count(), 1, "the list has one Lane samples entry");
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
        harness.state_mut().drum_ui.setup = true;
        harness.run_steps(3);
        assert!(harness.query_by_value(LANE_SAMPLES).is_some() || harness.query_by_label(LANE_SAMPLES).is_some(), "Drum Map Setup's Output uses the same name");
    }
}
