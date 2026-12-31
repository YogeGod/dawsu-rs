//! The Drums view: the drum rows on the timeline, the drum instrument slot, Drum Map Setup and the
//! Drum Map Editor. The drum logic is `dawsu_application::drum_view`'s; this draws it and calls it.

pub(crate) mod kits;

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

/// The General MIDI note for a drum name. The first line with a match wins. Every text of a match must be
/// in the name, in any order; the words inside one text ("bass drum") must follow each other.
const NOTE_BY_WORDS: &[(u8, &[&[&str]])] = &[
    (gm::RIM, &[&["rim"], &["rimshot"], &["cross stick"], &["crossstick"], &["side stick"], &["sidestick"]]),
    (gm::CLAP, &[&["clap"]]),
    (gm::KICK, &[&["kick"], &["bd"], &["bass drum"], &["bassdrum"]]),
    (gm::SNARE, &[&["snare"]]),
    (gm::PEDAL_HI_HAT, &[&["pedal", "hat"], &["pedal", "hihat"], &["pedal", "hh"]]),
    (gm::OPEN_HI_HAT, &[&["open", "hat"], &["open", "hihat"], &["open", "hh"], &["ohh"]]),
    (gm::CLOSED_HI_HAT, &[&["hat"], &["hihat"], &["hh"], &["chh"]]),
    (gm::HIGH_TOM, &[&["high", "tom"], &["hi", "tom"]]),
    (gm::LOW_TOM, &[&["low", "tom"], &["floor", "tom"]]),
    (gm::MID_TOM, &[&["mid", "tom"]]),
    (gm::HIGH_TOM, &[&["tom 1"]]),
    (gm::LOW_TOM, &[&["tom 3"]]),
    (gm::MID_TOM, &[&["tom"]]),
    (gm::CRASH, &[&["crash"], &["china"], &["splash"]]),
    (gm::RIDE, &[&["ride"], &["bell"]]),
    // Last, because "SD3 Crash" is a crash of Superior Drummer 3.
    (gm::SNARE, &[&["sd"]]),
];

/// The words and numbers of `name` in lower case, with a space around each: "Kick2" is " kick 2 ".
fn name_words(name: &str) -> String {
    let name = name.to_lowercase();
    let mut words = String::from(" ");
    for part in name.as_bytes().chunk_by(|a, b| a.is_ascii_digit() == b.is_ascii_digit() && a.is_ascii_alphanumeric() == b.is_ascii_alphanumeric()) {
        if part[0].is_ascii_alphanumeric() {
            words.extend(part.iter().map(|&b| char::from(b)));
            words.push(' ');
        }
    }
    words
}

/// `drumRowToMidiNote` for a row without its own note: the General MIDI note its name suggests
/// (Kick 36, Snare 38, Hi-Hat 42…), else 39.
pub fn drum_row_to_midi_note(name: &str) -> u8 {
    let words = name_words(name);
    let has_all = |wanted: &&[&str]| wanted.iter().all(|w| words.contains(&format!(" {w} ")));
    NOTE_BY_WORDS.iter().find(|(_, names)| names.iter().any(has_all)).map_or(gm::PERCUSSION, |(note, _)| *note)
}

/// `formatHostLatency`: one audio block's length ("10.7 ms" for 512 frames at 48 kHz).
pub fn format_host_latency(block_frames: u32, sample_rate: u32) -> String {
    format!("{:.1} ms", f64::from(block_frames) / f64::from(sample_rate) * 1000.0)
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
    pub(crate) kits: kits::Kits,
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
        self.kits.modal() || self.setup || self.editor || self.rebuild.is_open() || self.pack.is_some()
    }

    /// Clears map-scoped kit and VST3 dialogs when the open difficulty changes or closes.
    pub fn clear_for_map_change(&mut self, app: &mut Application) {
        app.cancel_drum_kit();
        self.kits = Default::default();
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
    // The instrument chip: the name cut to 18 characters, lit while an instrument plays the kit.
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
        // The lanes' own samples play: the loaded VST3 is switched off, not unloaded.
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
    state.kits.poll(ctx, app, drums);
    if let Some(result) = state.load.poll(app, drums) {
        report(app, result);
    }
    if state.load.is_running() {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    let rebuild_was_open = state.rebuild.is_open();
    let pack_was_open = state.pack.is_some();
    crate::drum_setup::show_setup_window(ctx, app, drums, view, scene, state);
    state.kits.dialog(ctx, app, drums);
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

/// MIDI notes, choke groups, presets and .dawsudrum files.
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
    crate::toasts::show(crate::toasts::Input {
        tone: "success",
        title: "Saved drum map".into(),
        body: dawsu_foundation::display_path(&path),
        ..Default::default()
    });
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/drums.rs"]
mod tests;
