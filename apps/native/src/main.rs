//! dawsu-native: dawsu! with a native egui UI, built beside the Tauri app until it covers every
//! feature (rust/DECISIONS.md ADR-002, ADR-003; rust/MAP.md). W0-1: open a map, see its hitsound
//! lanes, play it.
//!
//! `dawsu-native [path/to/map.osu]`

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod add_lane;
mod announce;
mod bounce;
mod chrome;
mod crash;
mod updater;
mod grid;
mod wave;
mod header;
mod icon_data;
mod browser;
mod closing;
mod colour;
mod copy_dialog;
mod coverage;
mod diagnostics;
mod dock;
mod drum_detect;
mod drum_vst;
mod drums;
mod edit_dialogs;
mod hit_card;
mod graph_window;
mod export;
mod input;
mod keysounds;
mod inspector;
mod lane_menu;
mod lanes;
mod menus;
mod midi_import;
mod mixer;
mod node_graph;
mod menus_data;
mod palette;
mod popovers;
mod prefs;
mod problems;
mod preview;
mod prompts;
mod quasimode;
mod revert;
mod quick_start;
mod roll;
mod schemes;
mod shared_base;
mod skin;
mod snap;
mod sound_sets;
mod strip;
mod spectrum;
mod status;
mod start;
mod stems;
mod tools;
mod theme;
mod time_sig;
mod timeline;
mod toasts;
mod transport;
mod volume_bubble;
#[cfg(test)]
mod smoke_tests;

use dawsu_application::Application;
use eframe::egui;
use std::path::PathBuf;
use std::time::Duration;

fn main() -> eframe::Result {
    crash::install();
    let mut app = Application::new();
    if let Some(map) = std::env::args_os().nth(1) {
        app.request_open(PathBuf::from(map));
    }
    let mut viewport = egui::ViewportBuilder::default().with_title("dawsu!").with_inner_size([1600.0, 900.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../icons/icon.png")) {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    let update_state = std::sync::Arc::new(updater::StagedUpdate::default());
    eframe::run_native("dawsu!", options, Box::new(|cc| {
        theme::apply(&cc.egui_ctx);
        theme::set_palette(&cc.egui_ctx, schemes::native_palette(&schemes::read()));
        let initial_zoom = prefs::read_scale();
        cc.egui_ctx.set_zoom_factor(initial_zoom);
        // egui quits on Ctrl+Q by default, with no question about unsaved edits; the Tauri app
        // has no quit key.
        cc.egui_ctx.options_mut(|o| o.quit_shortcuts.clear());
        Ok(Box::new(Native::new(app, update_state, initial_zoom)))
    }))
}

struct Native {
    app: Application,
    view: timeline::View,
    /// The lanes and song row of the open map, rebuilt when another map opens.
    lanes: timeline::Lanes,
    song: timeline::Song,
    rows_for: Option<PathBuf>,
    transport: transport::Transport,
    last_playhead: f64,
    token: Option<dawsu_application::ViewStateToken>,
    inspector: inspector::Inspector,
    scene: Option<dawsu_application::view::SceneSnapshot>,
    palette: palette::Palette,
    browser: browser::Browser,
    /// The Drums view (`drum_view` in the backend, as the Tauri app keeps it): its kits, the
    /// snapshot drawn from it, its revision when the scene was last built, and its windows.
    drums: dawsu_application::drum_view::DrumView,
    drum_view: Option<dawsu_application::drum_view::DrumViewSnapshot>,
    drum_rev: u64,
    drum_ui: drums::DrumUi,
    /// Tracks which `vst3_kit` starter map already auto-opened the drum instrument picker (PR #174).
    auto_opened_drum_picker_for: Option<PathBuf>,
    /// Keysounds mode: the piano roll in the lanes' place, and the map its summary was read for.
    keys_mode: bool,
    roll: roll::Roll,
    roll_for: Option<PathBuf>,
    /// The bottom panel's Mixer tab, and where it was drawn last frame.
    mixer: mixer::Mixer,
    mixer_rect: Option<egui::Rect>,
    /// One of the editor's questions (Review Save, unsaved changes...) was open last frame.
    prompt_open: bool,
    prompt_cache: prompts::PromptCache,
    /// Right-click quick tool picker position when open (`picker_requested`).
    tool_picker: Option<egui::Pos2>,
    /// The Export window, and the drum hit detection window.
    export: export::Export,
    drum_window: drum_detect::DrumWindow,
    /// Playback › Separate drums (AI)….
    stem_window: stems::StemWindow,
    /// Map › Node graph….
    graph: graph_window::GraphWindow,
    /// The bounce dialogs.
    kit_bounce: bounce::KitBounce,
    key_bounce: bounce::KeyBounce,
    /// Preferences.
    prefs: prefs::Prefs,
    /// The start screen.
    start: start::Start,
    /// The Quick start tour.
    quick: quick_start::QuickStart,
    /// The window's close, held for unsaved changes.
    closing: closing::Closing,
    /// VST3 Settings & State.
    drum_vst: drum_vst::DrumVstWindow,
    /// Revert mapset to original's question.
    revert: revert::Revert,
    /// The status bar's Next problem position.
    next_problem: usize,
    /// The overview's sibling-difficulty ribbon (Diffs).
    ribbon: diagnostics::Ribbon,
    /// View › Map preview (on at start, as Tauri's `mapPreview`), and what it shows.
    map_preview: bool,
    /// The preview is in its own window (Tauri `preview_window_open`); the panel says so.
    preview_window: bool,
    preview: preview::Preview,
    /// File › Import MIDI….
    midi_import: midi_import::MidiImport,
    /// The Playhead group's Centre.
    centre: bool,
    /// Which lanes show (Lane options: Used only, the filter).
    lane_options: popovers::LaneOptions,
    /// Map › Shared Base layer….
    shared_base: shared_base::SharedBase,
    toasts: toasts::Stack,
    /// Edit › Add lane… and the lane column's Add lane row.
    add_lane: add_lane::AddLane,
    /// The lane header's right-click menu and its dialogs (Tauri `openLaneMenu`).
    lane_menu: lane_menu::LaneMenu,
    /// Map › Copy hitsounds… (Tauri `openCopy`).
    copy: copy_dialog::CopyDialog,
    /// Map › Generate hitsound difficulty… (Tauri `openGenerate`).
    generate: prompts::GenerateDialog,
    /// View › Time signatures….
    time_sig: time_sig::TimeSignatures,
    /// Quantize…, Repeat…, Pattern stamp…, Edit range… and Scale by volume….
    edit_dialog: edit_dialogs::EditDialog,
    /// The hold-key tool quasimode, and whether a pointer stroke on the timeline is under way.
    quasimode: quasimode::Quasimode,
    stroke: bool,
    /// The toast a finished Save or Export write gets (Tauri `announceWrite`).
    writes: announce::Seen,
    /// Playback › Start playing from (Tauri `PlaybackStart`).
    playback_start: dawsu_application::presentation::PlaybackStart,
    /// Sound sets: Place, Save selection, Placement.
    sound_sets: sound_sets::SoundSets,
    /// Shared GitHub Releases updater state (launched on exit when armed).
    update_state: std::sync::Arc<updater::StagedUpdate>,
    /// Per-difficulty matched counts for the Shared Base difficulty strip.
    strip_matched: std::collections::HashMap<PathBuf, usize>,
    /// Last persisted UI zoom factor.
    last_zoom: f32,
    /// Where the Browser and Inspector were drawn last frame (the status bar's hover hints).
    panel_rects: (Option<egui::Rect>, Option<egui::Rect>),
    /// Background osu! link worker (`find_open_osu_map` / `reload_osu_editor`).
    osu_link_rx: Option<std::sync::mpsc::Receiver<OsuLinkDone>>,
    #[cfg(test)]
    pub(crate) open_map_dialog_requests: usize,
    #[cfg(test)]
    pub(crate) import_osz_dialog_requests: usize,
    #[cfg(test)]
    pub(crate) open_keysound_dialog_requests: usize,
}

enum OsuLinkDone {
    Open(Result<PathBuf, String>),
    Reload(dawsu_application::osu_link::OsuReloadResult),
}

fn resolve_dropped_path(paths: &[PathBuf]) -> Option<PathBuf> {
    if let Some(file) = paths.iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu") || e.eq_ignore_ascii_case("osz"))) {
        return Some(file.clone());
    }
    for dir in paths.iter().filter(|p| p.is_dir()) {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        let mut osu_files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")))
            .collect();
        osu_files.sort();
        if let Some(hs) = osu_files.iter().find(|p| {
            p.file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.to_ascii_lowercase().contains("[hitsounds"))
        }) {
            return Some(hs.clone());
        }
        if let Some(first) = osu_files.into_iter().next() {
            return Some(first);
        }
    }
    None
}

impl Native {
    fn new(app: Application, update_state: std::sync::Arc<updater::StagedUpdate>, initial_zoom: f32) -> Self {
        #[allow(unused_mut)]
        let mut prefs = prefs::Prefs::default();
        #[cfg(not(test))]
        if app.preferences().auto_check_updates {
            prefs.start_update_check(&update_state, true);
        }
        Self {
            app,
            view: timeline::View::default(),
            lanes: timeline::Lanes::default(),
            song: timeline::Song::default(),
            rows_for: None,
            transport: transport::Transport::default(),
            last_playhead: 0.0,
            token: None,
            inspector: inspector::Inspector::default(),
            scene: None,
            palette: palette::Palette::default(),
            browser: browser::Browser::default(),
            drums: dawsu_application::drum_view::DrumView::for_editor(),
            drum_view: None,
            drum_rev: 0,
            drum_ui: drums::DrumUi::default(),
            auto_opened_drum_picker_for: None,
            keys_mode: false,
            roll: roll::Roll::default(),
            roll_for: None,
            mixer: mixer::Mixer::default(),
            mixer_rect: None,
            prompt_open: false,
            prompt_cache: prompts::PromptCache::default(),
            tool_picker: None,
            export: export::Export::default(),
            drum_window: drum_detect::DrumWindow::default(),
            stem_window: stems::StemWindow::default(),
            graph: graph_window::GraphWindow::default(),
            kit_bounce: bounce::KitBounce::default(),
            key_bounce: bounce::KeyBounce::default(),
            prefs,
            start: start::Start::default(),
            quick: quick_start::QuickStart::default(),
            closing: closing::Closing::default(),
            drum_vst: drum_vst::DrumVstWindow::default(),
            revert: revert::Revert::default(),
            next_problem: 0,
            panel_rects: Default::default(),
            ribbon: diagnostics::Ribbon::default(),
            map_preview: true,
            preview_window: false,
            preview: preview::Preview::default(),
            midi_import: midi_import::MidiImport::default(),
            centre: false,
            lane_options: popovers::LaneOptions::default(),
            shared_base: shared_base::SharedBase::default(),
            toasts: toasts::Stack::default(),
            add_lane: add_lane::AddLane::default(),
            lane_menu: lane_menu::LaneMenu::default(),
            copy: copy_dialog::CopyDialog::default(),
            generate: prompts::GenerateDialog::default(),
            time_sig: time_sig::TimeSignatures::default(),
            edit_dialog: edit_dialogs::EditDialog::default(),
            quasimode: quasimode::Quasimode::default(),
            stroke: false,
            writes: announce::Seen::default(),
            playback_start: dawsu_application::presentation::PlaybackStart::default(),
            sound_sets: sound_sets::SoundSets::default(),
            update_state,
            strip_matched: std::collections::HashMap::new(),
            last_zoom: initial_zoom,
            osu_link_rx: None,
            #[cfg(test)]
            open_map_dialog_requests: 0,
            #[cfg(test)]
            import_osz_dialog_requests: 0,
            #[cfg(test)]
            open_keysound_dialog_requests: 0,
        }
    }

    fn pick_and_open_map(&mut self) {
        #[cfg(test)]
        {
            self.open_map_dialog_requests += 1;
        }
        #[cfg(not(test))]
        if let Some(map) = rfd::FileDialog::new().add_filter("osu! difficulty", &["osu"]).pick_file() {
            self.app.request_open(map);
            self.start.home = false;
        }
    }

    fn pick_and_import_osz(&mut self) {
        #[cfg(test)]
        {
            self.import_osz_dialog_requests += 1;
        }
        #[cfg(not(test))]
        if let Some(path) = rfd::FileDialog::new().set_title("Import an .osz").add_filter("osu! beatmap archive", &["osz"]).pick_file() {
            self.app.request_open(path);
            self.start.home = false;
        }
    }

    fn pick_and_open_keysound_project(&mut self) {
        #[cfg(test)]
        {
            self.open_keysound_dialog_requests += 1;
        }
        #[cfg(not(test))]
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Open Keysound project")
            .add_filter("dawsu! Keysound project", &["dawsuks"])
            .pick_file()
        {
            self.keys_mode = true;
            self.roll.run(
                &mut self.app,
                roll::Ask::Send(serde_json::json!({ "kind": "load_dawsuks", "path": path.to_string_lossy() })),
            );
        }
    }

    fn spawn_open_from_osu(&mut self) {
        if self.osu_link_rx.is_some() {
            return;
        }
        let songs = Some(self.app.preferences().songs_folder.clone()).filter(|s| !s.as_os_str().is_empty());
        let (tx, rx) = std::sync::mpsc::channel();
        self.osu_link_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(OsuLinkDone::Open(dawsu_application::osu_link::find_open_osu_map(songs.as_deref())));
        });
    }

    fn spawn_osu_reload(&mut self) {
        if self.osu_link_rx.is_some() {
            return;
        }
        let Some(doc) = self.app.document() else { return };
        let path = doc.path.clone();
        let id = dawsu_application::osu_link::SavedMapIdentity::from_document(doc);
        let (tx, rx) = std::sync::mpsc::channel();
        self.osu_link_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(OsuLinkDone::Reload(dawsu_application::osu_link::reload_osu_editor(&path, &id)));
        });
    }

    fn poll_osu_link(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.osu_link_rx else { return };
        match rx.try_recv() {
            Ok(OsuLinkDone::Open(Ok(map))) => {
                self.osu_link_rx = None;
                self.app.request_open(map);
                self.start.home = false;
            }
            Ok(OsuLinkDone::Open(Err(error))) => {
                self.osu_link_rx = None;
                self.app.set_status(format!("Open from osu!: {error}"));
            }
            Ok(OsuLinkDone::Reload(res)) => {
                self.osu_link_rx = None;
                let tone = if res.status.starts_with("reloaded") {
                    "success"
                } else if res.status == "lazer_external_edit" {
                    "info"
                } else {
                    "warning"
                };
                toasts::show(toasts::Input { tone, title: "Reload in osu!".into(), body: res.message, ..Default::default() });
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.osu_link_rx = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
    }

    /// Fits the whole difficulty across the visible timeline width (Browser and Inspector are 252 px).
    fn fit_timeline(&mut self, ctx: &egui::Context) {
        let total = ctx.content_rect().width();
        let prefs = self.app.preferences();
        let width = f64::from(
            total
                - timeline::header_width(total)
                - if prefs.show_browser { 252.0 } else { 0.0 }
                - if prefs.show_inspector { 252.0 } else { 0.0 },
        )
        .max(200.0);
        self.view.start_ms = 0.0;
        self.view.ms_per_px = self.app.duration_ms().max(1000.0) / width;
    }
}

/// Keysounds mode's keys (Tauri `KeysoundsModal` `onKeydown`): Ctrl+Z and Ctrl+Y undo and redo the
/// keysound edits, Space plays, Home goes to the start, L cycles, Delete removes the selected note;
/// only the plain tool keys 1-4 reach the editor's keymap.
fn keysound_keys(ctx: &egui::Context, app: &mut Application, roll: &mut roll::Roll) {
    let events: Vec<(egui::Key, egui::Key, bool, bool, egui::Modifiers)> = ctx.input(|i| i.events.iter().filter_map(|e| match e {
        egui::Event::Key { key, physical_key, pressed, repeat, modifiers } => Some((*key, physical_key.unwrap_or(*key), *pressed, *repeat, *modifiers)),
        _ => None,
    }).collect());
    use egui::Key;
    for (key, physical, pressed, repeat, m) in events {
        // Musical Typing reads keys by their place on the keyboard (Tauri `event.code`).
        let code = keysounds::key_code(physical);
        if !pressed {
            if let Some(code) = code {
                keysounds::typing_key_up(&mut roll.held, code);
            }
            continue;
        }
        if m.alt && !m.ctrl && !m.mac_cmd && physical == Key::K {
            roll.typing.enabled = !roll.typing.enabled;
            roll.held.clear();
            continue;
        }
        if let Some(code) = code.filter(|_| roll.typing.enabled)
            && let Some(action) = keysounds::typing_key_down(&mut roll.typing, &mut roll.held, code, m.ctrl, m.mac_cmd, m.alt, repeat)
        {
            if let keysounds::TypingAction::Note(pitch, velocity) = action {
                roll.preview(app, pitch, velocity);
                if keysounds::typed_note_records(app.tap_recording_armed(), app.is_playing(), roll.track_id()) {
                    let start = app.position_ms().round().max(0.0);
                    roll.send(app, serde_json::json!({ "kind": "add_note", "trackId": roll.track_id(), "startMs": start, "endMs": start + 250.0, "pitch": pitch, "velocity": velocity }));
                }
            }
            continue;
        }
        if key == Key::Escape && roll.chords_open {
            roll.chords_open = false;
            continue;
        }
        if m.command && !m.alt {
            match key {
                Key::Z if !m.shift => {
                    roll.send(app, serde_json::json!({ "kind": "undo" }));
                }
                Key::Y | Key::Z => {
                    roll.send(app, serde_json::json!({ "kind": "redo" }));
                }
                _ => {}
            }
        } else if !m.command && !m.alt && !m.shift {
            match key {
                Key::Space => app.command("play"),
                Key::Home => app.command("start"),
                Key::L if !roll.typing.enabled => app.command("cycle"),
                Key::Delete | Key::Backspace => {
                    if let (Some(track), Some(index)) = (roll.track_id(), roll.selected.take()) {
                        roll.send(app, serde_json::json!({ "kind": "delete_note", "trackId": track, "noteIndex": index }));
                    }
                }
                _ => {}
            }
        }
    }
}

fn mix(app: &mut Application, keys: &[String], operation: &str) {
    let lanes: Vec<_> = keys.iter().filter_map(|k| dawsu_application::presentation::lane_by_key(app, k).ok()).collect();
    let clicked = lanes.first().cloned();
    dawsu_application::presentation::mix_lanes(app, lanes, operation, clicked);
}

impl Native {
    /// Saves a change to the lane layout (names, order) with the session, as the folder fold does.
    fn edit_layout(&mut self, change: impl FnOnce(&mut dawsu_application::LaneLayout)) {
        let mut layout = self.app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
        change(&mut layout);
        if let Err(error) = self.app.set_lane_layout(layout).and_then(|()| self.app.save_session()) {
            self.app.set_error(Some(error));
        }
    }

    /// Deletes the lane with this scene source key, in one undo step (the − button, Delete lane…).
    fn remove_lane(&mut self, key: &str) {
        let found = self.app.document().and_then(|d| {
            let lane = d.composer.hitsounds().lanes().iter().find(|l| dawsu_application::presentation::scene_lane_key(&l.identity) == key)?.identity.clone();
            Some((d.path.clone(), lane, d.composer.history.version()))
        });
        let result = found.ok_or_else(|| "A chosen lane no longer exists. Pick the lanes again.".to_string()).and_then(|(map, lane, revision)| self.app.delete_lane(&map, &lane, revision));
        if let Err(error) = result {
            self.app.set_error(Some(error));
        }
    }

    /// Tauri `deleteActiveLane`: a lane without hits goes at once, else after a question.
    fn ask_delete(&mut self, source_key: String, name: String, hits: usize) {
        if hits == 0 {
            self.remove_lane(&source_key);
        } else if !self.app.is_busy()
            && !self.app.is_stroke_open()
            && let Some(map) = self.app.document().map(|d| d.path.clone())
        {
            self.lane_menu.delete = Some((lane_menu::Target { map, source_key }, name, hits));
        }
    }

    /// Runs a lane menu item on `self.lanes.rows[row]` (Tauri `runMenuEntry`'s lane and onLane rows).
    fn lane_item(&mut self, item: lane_menu::Item, row: usize) {
        use lane_menu::Item;
        let (Some(lane), Some(map)) = (self.lanes.rows.get(row).cloned(), self.app.document().map(|d| d.path.clone())) else { return };
        let target = lane_menu::Target { map: map.clone(), source_key: lane.source_key.clone() };
        let result = match item {
            Item::Rename => {
                let alias = self.app.document().and_then(|d| d.lane_layout()).and_then(|l| l.lane_names.get(&lane.colour_key).cloned()).unwrap_or_default();
                self.lane_menu.rename = Some((target, lane.colour_key.clone(), lane.default_name.clone(), alias));
                Ok(())
            }
            Item::MoveUp | Item::MoveDown => {
                let dir = if item == Item::MoveUp { -1 } else { 1 };
                let adjacent = lane_menu::adjacent_for_move(&self.lanes, row, dir, self.inspector.drums).map(|a| self.lanes.rows[a].colour_key.clone());
                if let (Some(adjacent), Some(scene)) = (adjacent, self.scene.as_ref()) {
                    // Every shown lane in its saved order, not only the filtered rows (Tauri `savedLaneRows`).
                    let base: Vec<usize> = if scene.lane_order.is_empty() { (0..scene.lanes.len()).collect() } else { scene.lane_order.clone() };
                    let saved: Vec<String> = timeline::saved_order(scene, base).into_iter().filter_map(|r| scene.lanes.get(r).map(|l| l.colour_key.clone())).collect();
                    let old = self.app.document().and_then(|d| d.lane_layout()).map(|l| l.lane_order.clone()).unwrap_or_default();
                    if let Some(order) = lane_menu::move_order(&saved, &old, &lane.colour_key, &adjacent, dir) {
                        self.edit_layout(|layout| layout.lane_order = order);
                    }
                }
                Ok(())
            }
            Item::ReplaceSample => {
                // `replace_lane_sample` works on the active lane.
                self.app.set_active_lane(lane.scene_row);
                let identity = self.app.document().and_then(|d| d.composer.lanes.get(lane.scene_row).cloned());
                if let Some(identity) = identity
                    && let Some(file) = rfd::FileDialog::new().add_filter("Sample", &["wav", "ogg", "mp3"]).pick_file()
                {
                    self.app.replace_lane_sample(&map, &identity, &file)
                } else {
                    Ok(())
                }
            }
            Item::Colour => {
                self.lane_menu.colour = Some((map, lane.colour_key.clone(), lane.name.clone()));
                Ok(())
            }
            Item::AddLayer => {
                if !self.app.is_busy() {
                    self.app.set_active_lane(lane.scene_row);
                    self.app.command("addNumberedLayer");
                }
                Ok(())
            }
            Item::Clone => self.app.clone_sample_variant(lane.scene_row).map(|_| ()),
            Item::Alternate => self.app.alternate_variants(lane.scene_row, lane.scene_row + 1).map(|_| ()),
            Item::AddLane => {
                self.add_lane.open(&mut self.app);
                Ok(())
            }
            Item::Delete => {
                self.ask_delete(target.source_key, lane.name.clone(), lane.hit_count);
                Ok(())
            }
        };
        if let Err(error) = result {
            self.app.set_error(Some(error));
        }
    }
}

impl eframe::App for Native {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw_ui(ui);
    }

    fn on_exit(&mut self) {
        self.update_state.launch_if_staged(&dawsu_application::data_folder());
    }
}

impl Native {
    fn draw_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.app.poll();
        self.prefs.poll_updates(&ctx);
        self.poll_osu_link(&ctx);
        self.roll.poll_background(&ctx, &mut self.app);
        let closing = closing::guard(&ctx, &mut self.app, &mut self.closing, &self.update_state, &mut self.prefs.update_armed);
        let path = self.app.document().map(|d| d.path.clone());
        // Edits, undo and mutes change the view state: the lanes are read again when it does.
        // The scene (lanes, selection, snap, coverage) is built once per view state and shared.
        // A new map or an edit can change the drum rows (Tauri `sync_on_document_open` each tick).
        self.drums.sync_on_document_open(&mut self.app);
        let token = self.app.view_state_token();
        if self.token != Some(token) || self.drum_rev != self.drums.revision() {
            self.drum_rev = self.drums.revision();
            self.scene = dawsu_application::view::snapshot_view(&self.app, true).scene;
            // The drum rows decorate the scene as the Tauri `DrumView::decorate` does.
            let keys: Vec<(String, String)> = self.scene.as_ref().map(|s| s.lanes.iter().map(|l| (l.key.clone(), l.source_key.clone())).collect()).unwrap_or_default();
            let decorated = self.scene.as_ref().and_then(|s| self.drums.build_decorated_view(&self.app, Some((s.lane_order.as_slice(), keys.as_slice()))));
            self.drum_view = decorated.as_ref().map(|d| d.drum_view.clone());
            if let (Some(scene), Some(rows)) = (self.scene.as_mut(), decorated.and_then(|d| d.drum_rows)) {
                scene.drum_rows = Some(rows);
            }
            let drum_rows = self.scene.as_ref().and_then(|s| s.drum_rows.as_ref()).filter(|_| self.drum_view.as_ref().is_some_and(|v| v.enabled));
            self.lanes = match (self.scene.as_ref(), drum_rows) {
                (Some(scene), Some(rows)) => timeline::drum_lanes_with(scene, rows, &self.lane_options),
                (Some(scene), None) => timeline::lanes_with(scene, &self.lane_options),
                _ => timeline::Lanes::default(),
            };
            self.strip_matched.clear();
            if self.app.shared_base_enabled() {
                for diff in self.app.shared_base_diff_projections(5.0) {
                    self.strip_matched.insert(PathBuf::from(diff.path), diff.matched);
                }
            }
            self.view.clear_cache();
        }
        // Persist interface scale whenever changed via Preferences or Ctrl+=/Ctrl+-/Ctrl+0.
        let zoom_now = ctx.zoom_factor();
        if (zoom_now - self.last_zoom).abs() > 0.005 {
            self.last_zoom = zoom_now;
            prefs::write_scale(zoom_now);
        }
        // Handle .osu, .osz, or mapset folders dropped onto the native window.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if let Some(file) = resolve_dropped_path(&dropped) {
            self.app.request_open(file);
            self.start.home = false;
        }
        self.token = Some(token);
        let lazer = self.app.document().is_some_and(|d| dawsu_application::osu_link::is_lazer_external_edit_path(&d.path));
        let saved_now = self.writes.frame(announce::View { status: self.app.status().to_string(), error: self.app.error().is_some(), dirty: self.app.is_dirty(), has_map: self.app.document().is_some(), lazer });
        if saved_now && self.app.preferences().reload_osu_after_save {
            self.spawn_osu_reload();
        }
        if path != self.rows_for {
            self.song = timeline::song(&self.app);
            self.rows_for = path.clone();
            // Open where the hits start, not at 0:00 (Pan's first object is at 0:29.582).
            let first = self.lanes.rows.iter().filter_map(|r| r.hits_ms.first().copied()).fold(f64::INFINITY, f64::min);
            self.view = timeline::View { start_ms: if first.is_finite() { first - 1000.0 } else { 0.0 }, ..timeline::View::default() };
            // A new difficulty starts with every lane and no filter, as Tauri's does (Used only is a
            // snapshot of the last one's lanes); the rows are built again on the next frame.
            if self.lane_options != popovers::LaneOptions::default() {
                self.lane_options = popovers::LaneOptions::default();
                self.token = None;
            }
            self.inspector.objects = self.song.points.iter().map(|p| p.1).collect();
        }
        // PR #174: auto-open drum instrument picker once when opening a `vst3_kit` starter map with no VST3 loaded.
        if let Some(scene) = self.scene.as_ref()
            && scene.starter_mode == Some("vst3_kit")
            && self.app.drum_vst().is_none()
            && self.auto_opened_drum_picker_for.as_ref() != Some(&scene.path)
        {
            self.auto_opened_drum_picker_for = Some(scene.path.clone());
            self.drum_ui.force_open_picker = true;
        }
        self.inspector.drums = self.drum_view.as_ref().is_some_and(|v| v.enabled);
        // The waveform arrives after the map opens: refresh the song row when it does.
        if self.song.peaks.len() != self.app.active_waveform().len() {
            self.song = timeline::song(&self.app);
        }
        let other_modal = self.drum_ui.modal()
            || stems::modal(&self.stem_window)
            || self.graph.modal()
            || bounce::modal(&self.kit_bounce, &self.key_bounce)
            || self.prefs.open
            || self.revert.modal()
            || self.midi_import.is_open()
            || self.add_lane.open
            || self.lane_menu.modal()
            || self.inspector.modal()
            || self.copy.open
            || self.generate.open
            || self.time_sig.open
            || self.edit_dialog.is_open()
            || self.sound_sets.modal()
            || self.export.open
            || self.drum_window.open
            || self.drum_vst.open
            || self.shared_base.modal()
            || !self.app.sound_set_prompts().is_empty()
            || closing
            || self.prompt_open;
        // Keys run the editor's keymap (the Tauri app's shortcuts: tools 1-4, Delete, Ctrl+Z, Space...),
        // except while the time readout holds typed text or a modal dialog is open.
        if !other_modal && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::K)) {
            self.lane_menu.open = None;
            self.tool_picker = None;
            self.palette.open();
        }
        // Keysounds mode reads its summary on entry and again for another map.
        if self.keys_mode && self.roll_for != path {
            self.roll_for = path.clone();
            if path.is_some() {
                self.roll.refresh(&mut self.app);
            }
        }
        let keys_free = self.app.document().is_some() && !transport::typing(&self.transport) && !self.palette.is_open() && !other_modal && !self.start.home && self.lane_menu.open.is_none() && self.tool_picker.is_none() && !ctx.egui_wants_keyboard_input();
        // Arrow and page keys over the Mixer step its faders; the timeline does not get them.
        // Keys over a floating window (the node graph, Export, Drum detection, a menu) belong to it,
        // not the timeline behind it; Space still plays.
        let over_graph = ctx.input(|i| i.pointer.hover_pos()).and_then(|p| ctx.layer_id_at(p)).is_some_and(|layer| layer.order != egui::Order::Background);
        let over_mixer = self.mixer.open && ctx.input(|i| i.pointer.hover_pos()).zip(self.mixer_rect).is_some_and(|(p, r)| r.contains(p));
        // A menu, window or the loss of focus ends a held tool key (Tauri `quasimode.cancel`).
        if self.quasimode.is_active() && (!keys_free || !ctx.input(|i| i.focused)) {
            self.quasimode.cancel(&mut quasimode::AppHost { app: &mut self.app, dragging: self.stroke }, true);
        }
        if keys_free && self.keys_mode && !over_graph {
            // Plain 1 to 4 are the tool quasimode here too (Tauri `keysoundsToolKey`); every other key
            // stays with Keysounds mode.
            let now = ctx.input(|i| i.time) * 1000.0;
            let tool_keys = quasimode::build_tool_key_map(&self.app.shortcuts());
            let digits: Vec<(egui::Key, bool, bool, egui::Modifiers)> = ctx.input(|i| i.events.iter().filter_map(|e| match e {
                egui::Event::Key { key: key @ (egui::Key::Num1 | egui::Key::Num2 | egui::Key::Num3 | egui::Key::Num4), pressed, repeat, modifiers, .. }
                    if !*pressed || !(modifiers.ctrl || modifiers.command || modifiers.shift || modifiers.alt) => Some((*key, *pressed, *repeat, *modifiers)),
                _ => None,
            }).collect());
            let mut host = quasimode::AppHost { app: &mut self.app, dragging: self.stroke };
            for (key, pressed, repeat, m) in digits {
                let Some(c) = quasimode::key_char(key) else { continue };
                if pressed {
                    self.quasimode.key_down(&mut host, &tool_keys, c, m.ctrl || m.command, m.shift, m.alt, repeat, now);
                } else {
                    self.quasimode.key_up(&mut host, c, now);
                }
            }
            self.quasimode.tick(&mut host, now);
            if self.quasimode.is_active() {
                ctx.request_repaint_after(std::time::Duration::from_millis(30));
            }
            keysound_keys(&ctx, &mut self.app, &mut self.roll);
        } else if keys_free {
            // The Menu key or Shift+F10 opens the active lane's menu at its header (Tauri `openLaneMenu`).
            if !over_graph && !self.app.is_busy() && !self.app.is_stroke_open() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Menu) || i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10)) {
                let active = self.app.active_lane();
                let at = self.view.header_rects.iter().find(|(row, _)| self.lanes.rows.get(*row).is_some_and(|r| r.members.contains(&active)));
                if let (Some(&(row, rect)), Some(map)) = (at, path.clone()) {
                    self.lane_menu.open = Some((lane_menu::Target { map, source_key: self.lanes.rows[row].source_key.clone() }, rect.left_bottom()));
                }
            }
            // Tool keys: a tap picks the tool, a hold picks it until release (Tauri's quasimodes).
            let now = ctx.input(|i| i.time) * 1000.0;
            let tool_keys = quasimode::build_tool_key_map(&self.app.shortcuts());
            let key_events: Vec<(egui::Key, bool, bool, egui::Modifiers)> = ctx.input(|i| i.events.iter().filter_map(|e| match e {
                // Key-ups always end a held key, wherever the pointer is (Tauri listens on the window).
                egui::Event::Key { key, pressed, repeat, modifiers, .. } if !over_graph || !*pressed => Some((*key, *pressed, *repeat, *modifiers)),
                _ => None,
            }).collect());
            let mut host = quasimode::AppHost { app: &mut self.app, dragging: self.stroke };
            let mut taken = Vec::new();
            for (key, pressed, repeat, m) in key_events {
                let Some(c) = quasimode::key_char(key) else { continue };
                if !pressed {
                    self.quasimode.key_up(&mut host, c, now);
                } else if self.quasimode.key_down(&mut host, &tool_keys, c, m.ctrl || m.command, m.shift, m.alt, repeat, now) {
                    taken.push(key);
                }
            }
            self.quasimode.tick(&mut host, now);
            if self.quasimode.is_active() {
                ctx.request_repaint_after(std::time::Duration::from_millis(30));
            }
            // Set again by their parts this frame when they still have the keyboard.
            let browser_keys = std::mem::take(&mut self.browser.row_focused);
            let mark_keys = problems::MARK_FOCUSED.swap(false, std::sync::atomic::Ordering::Relaxed);
            let presses: Vec<_> = ctx.input(|i| i.events.iter().filter_map(|e| match e {
                egui::Event::Key { key, pressed: true, .. } if over_graph && *key != egui::Key::Space => None,
                // A focused Browser sample row takes Up, Down and Enter (Tauri `sampleKey`).
                egui::Event::Key { key: egui::Key::ArrowUp | egui::Key::ArrowDown | egui::Key::Enter, pressed: true, .. } if browser_keys => None,
                // A focused problem-strip mark takes Left, Right, Home and End (Tauri `problemMarkHandlers`).
                egui::Event::Key { key: egui::Key::ArrowLeft | egui::Key::ArrowRight | egui::Key::Home | egui::Key::End, pressed: true, .. } if mark_keys => None,
                egui::Event::Key { key, pressed: true, modifiers, .. } if taken.contains(key) && !(modifiers.ctrl || modifiers.shift || modifiers.alt || modifiers.command) => None,
                egui::Event::Key { key, pressed: true, modifiers, .. } if over_mixer && !(modifiers.ctrl || modifiers.alt || modifiers.command) && matches!(key, egui::Key::ArrowUp | egui::Key::ArrowDown | egui::Key::ArrowLeft | egui::Key::ArrowRight | egui::Key::PageUp | egui::Key::PageDown | egui::Key::Home | egui::Key::End) => None,
                egui::Event::Key { key, pressed: true, modifiers, .. } => input::chord(*key, *modifiers),
                _ => None,
            }).collect());
            // Tap record: while armed, A to L tap (and record) the visible lanes 1 to 9 instead of their
            // commands (Tauri `tapLaneSlotForKey`, `resolveVisibleTapRow`).
            let armed = self.app.tap_recording_armed();
            let taps: Vec<usize> = ctx.input(|i| i.events.iter().filter_map(|e| match e {
                egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } if !over_graph => input::tap_slot(*key, *modifiers, armed),
                _ => None,
            }).collect());
            let visible: Vec<usize> = self.lanes.header.iter().filter_map(|h| match h { lanes::HeaderRow::Lane(i) => Some(self.lanes.rows[*i].scene_row), _ => None }).collect();
            for slot in taps {
                if let Some(&row) = visible.get(slot) {
                    self.app.tap_lane(row);
                }
            }
            let presses: Vec<_> = presses.into_iter().filter(|chord| !(armed && input::tap_slot_chord(chord))).collect();
            // N and Shift+N step through the Coverage review's issues (Tauri handles them before the keymap).
            let coverage_step = ctx.input(|i| i.events.iter().find_map(|e| match e {
                egui::Event::Key { key: egui::Key::N, pressed: true, modifiers, .. } if !over_graph && !(modifiers.ctrl || modifiers.alt || modifiers.command) => Some(!modifiers.shift),
                _ => None,
            }));
            if let (Some(forward), Some(scene)) = (coverage_step, self.scene.as_ref()) {
                coverage::step_playhead(&mut self.app, scene, self.inspector.coverage_filter, forward);
            }
            for chord in presses.into_iter().filter(|chord| coverage_step.is_none() || chord.key != dawsu_editor::keys::Key::N) {
                self.app.key(chord);
            }
        } else if (self.app.document().is_none() || self.start.home)
            && !self.palette.is_open()
            && !other_modal
            && !ctx.egui_wants_keyboard_input()
        {
            // Only global Start-screen shortcuts run here so pressing Delete/Ctrl+Z/Space on Start
            // never mutates or plays a hidden open beatmap (`start.home == true`).
            let presses: Vec<_> = ctx.input(|i| i.events.iter().filter_map(|e| match e {
                egui::Event::Key { key, pressed: true, modifiers, .. } => input::chord(*key, *modifiers),
                _ => None,
            }).collect());
            for chord in presses {
                let start_safe = self
                    .app
                    .keymap()
                    .commands_for(chord.combination())
                    .any(|id| matches!(id, "open" | "help" | "importOsz" | "openHitsoundFolder"));
                if start_safe {
                    self.app.key(chord);
                }
            }
        }

        // The header row as Tauri's (`header.rs`): mark, menus, map chip, transport, Export…, Save, panels.
        // On the Start screen (no open map or File › Start screen), show only brand + menus pill.
        let showing_start = self.app.document().is_none() || self.start.home;
        let chrome_fill = theme::palette().chrome;
        let rules = {
            let scene = self.scene.as_ref();
            let active = self.app.active_lane();
            let busy_job = self.app.is_busy();
            menus::Rules {
                busy_job,
                busy: busy_job || self.app.is_stroke_open(),
                keys_mode: self.keys_mode,
                keys_can_undo: self.roll.summary.as_ref().is_some_and(|s| s.can_undo),
                keys_can_redo: self.roll.summary.as_ref().is_some_and(|s| s.can_redo),
                selection: scene.and_then(|s| s.selection.as_ref()).map_or(0, |s| s.count),
                range: scene.is_some_and(|s| s.range.is_some()),
                placement: scene.is_some_and(|s| s.placement.is_some()),
                history_position: scene.map_or(0, |s| s.history_position),
                history_len: scene.map_or(0, |s| s.history.len()),
                stem_loaded: self.app.has_drum_stem(),
                active_lane_deletable: scene.and_then(|s| s.lanes.get(active)).is_some_and(|l| l.can_delete),
                original_snapshot: self.app.has_original_snapshot(),
                undo_revert: self.app.can_undo_revert(),
            }
        };
        let menu_checks = menus::Checks { map_preview: self.map_preview, used_only: self.lane_options.used.is_some(), show_waveform: self.view.show_waveform, sound_first: self.view.sound_first, playback_start: self.playback_start, rules };
        let selection_time = self.scene.as_ref().and_then(|s| s.selection.as_ref()).filter(|s| s.count > 0).map(|s| transport::osu_timestamp(s.start));
        let mut header_right = header::Right::default();
        let asked = egui::Panel::top("menu").exact_size(52.0).frame(egui::Frame::new().fill(chrome_fill).inner_margin(egui::Margin::symmetric(16, 0))).show(ui, |ui| {
            let bar_rect = ui.max_rect();
            let asked = ui.horizontal_centered(|ui| {
                header::brand(ui);
                ui.add_space(12.0);
                chrome::divider(ui);
                ui.add_space(12.0);
                let asked = egui::Frame::new().fill(theme::palette().panel).corner_radius(6).inner_margin(egui::Margin::symmetric(12, 0)).show(ui, |ui| {
                    ui.set_height(32.0);
                    let w = menus::bar_width(ui);
                    ui.set_max_width(w);
                    ui.horizontal_centered(|ui| {
                        egui::MenuBar::new().ui(ui, |ui| {
                            let p = theme::palette();
                            ui.spacing_mut().item_spacing.x = 14.0;
                            ui.spacing_mut().button_padding = egui::vec2(0.0, 4.0);
                            ui.visuals_mut().button_frame = false;
                            ui.visuals_mut().widgets.inactive.fg_stroke.color = p.text;
                            ui.visuals_mut().widgets.hovered.bg_fill = egui::Color32::TRANSPARENT;
                            ui.visuals_mut().widgets.hovered.weak_bg_fill = egui::Color32::TRANSPARENT;
                            ui.visuals_mut().widgets.open.bg_fill = egui::Color32::TRANSPARENT;
                            ui.visuals_mut().widgets.open.weak_bg_fill = egui::Color32::TRANSPARENT;
                            ui.visuals_mut().widgets.hovered.fg_stroke.color = p.focus;
                            ui.visuals_mut().widgets.open.fg_stroke.color = p.focus;
                            menus::show(ui, &mut self.app, menu_checks)
                        }).inner
                    }).inner
                }).inner;
                if !showing_start {
                    ui.add_space(12.0);
                    // Reserve ~316 px for right-side controls (Export/Save/panels) + ~560 px for transport
                    // + 24 px gaps so map_chip never crowds transport into Export….
                    let chip_max = (ui.available_width() - 316.0 - 560.0 - 24.0).clamp(120.0, 290.0);
                    header::map_chip(ui, &mut self.app, self.scene.as_ref(), chip_max);
                    let mixer_active = self.mixer.open && self.app.preferences().show_controller;
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        header_right = header::right(ui, &mut self.app, mixer_active);
                        ui.add_space(8.0);
                        // Transport sits centered in the remaining space between map_chip and Export…,
                        // strictly clipped to that rect so it can never overlap Export….
                        let transport_slot = ui.available_rect_before_wrap();
                        if transport_slot.width() > 40.0 {
                            ui.scope_builder(egui::UiBuilder::new().max_rect(transport_slot), |ui| {
                                ui.set_clip_rect(transport_slot);
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.add_space(((transport_slot.width() - 528.0) / 2.0).max(0.0));
                                    transport::show(ui, &mut self.app, &mut self.transport, selection_time.as_deref(), self.playback_start);
                                });
                            });
                        }
                    });
                }
                asked
            }).inner;
            if showing_start {
                let y = bar_rect.bottom() - 0.5;
                ui.painter().line_segment([egui::pos2(bar_rect.left() - 16.0, y), egui::pos2(bar_rect.right() + 16.0, y)], egui::Stroke::new(1.0, theme::palette().border));
            }
            asked
        }).inner;
        if header_right.export {
            self.export.open = true;
        }
        if header_right.toggle_mixer {
            let active = self.mixer.open && self.app.preferences().show_controller;
            if active {
                self.mixer.open = false;
            } else {
                if !self.app.preferences().show_controller {
                    self.app.update_preferences(|pr| pr.show_controller = true);
                    self.app.save_preferences();
                }
                self.mixer.open();
            }
        }
        {
                match asked {
                    Some(menus::Ask::OpenMap) => self.pick_and_open_map(),
                    Some(menus::Ask::Window("importOsz")) => self.pick_and_import_osz(),
                    Some(menus::Ask::Window("shortcuts")) => self.prefs.show_tab("shortcuts"),
                    Some(menus::Ask::Palette) => self.palette.open(),
                    Some(menus::Ask::PlaybackStart(mode)) => self.playback_start = mode,
                    Some(menus::Ask::KeysHistory(undo)) => {
                        self.roll.send(&mut self.app, serde_json::json!({ "kind": if undo { "undo" } else { "redo" } }));
                    }
                    Some(menus::Ask::Window("drumDetection")) => self.drum_window.open = true,
                    Some(menus::Ask::Window("separateDrumsAi")) => self.stem_window.show(),
                    Some(menus::Ask::Window("nodeGraph")) => self.graph.show(),
                    // View › Map preview: on or off for this window only, as Tauri keeps it.
                    Some(menus::Ask::Window("mapPreview")) => self.map_preview = !self.map_preview,
                    Some(menus::Ask::Window("preferences")) => self.prefs.show(),
                    Some(menus::Ask::Window("folders")) => self.prefs.show_tab("folders"),
                    Some(menus::Ask::Window("viewSettings")) => self.prefs.show_tab("view"),
                    Some(menus::Ask::Window("startScreen")) => self.start.home = true,
                    Some(menus::Ask::Window("export")) => self.export.open = true,
                    Some(menus::Ask::Window("quickStart")) => self.quick.open(),
                    Some(menus::Ask::Window("audioOutput")) => self.prefs.show_tab("audio"),
                    Some(menus::Ask::Window("keysounds")) => self.keys_mode = true,
                    Some(menus::Ask::Window("drumMap")) => self.drum_ui.setup = true,
                    Some(menus::Ask::Window("generate")) => self.generate.open(&self.app),
                    Some(menus::Ask::Window("copyHitsounds")) => {
                        if !self.app.is_busy()
                            && let Some(scene) = self.scene.as_ref()
                        {
                            self.copy = copy_dialog::CopyDialog::start(scene);
                        }
                    }
                    Some(menus::Ask::Window("openFromOsu")) => self.spawn_open_from_osu(),
                    Some(menus::Ask::Window("openCrashLogs")) => {
                        let folder = dawsu_application::folders::Folder::CrashLogs;
                        if let Err(error) = folder.resolve(None, None, &dawsu_application::data_folder(), None).and_then(|path| folder.open(&path)) {
                            toasts::show(toasts::Input { tone: "error", title: "Could not open crash log folder".into(), body: error.clone(), ..Default::default() });
                            self.app.set_error(Some(format!("Could not open crash log folder: {error}")));
                        }
                    }
                    Some(menus::Ask::Window(id @ ("helpWiki" | "helpFaq" | "helpBugReport"))) => {
                        use dawsu_application::folders::HelpLink;
                        let (link, label) = match id { "helpWiki" => (HelpLink::Wiki, "Wiki"), "helpFaq" => (HelpLink::Faq, "FAQ"), _ => (HelpLink::BugReport, "Bug Report") };
                        if let Err(error) = dawsu_application::folders::open_external_url(link.url()) {
                            // Tauri `openHelpLink`: the status says it and a toast too.
                            toasts::show(toasts::Input { tone: "error", title: format!("Could not open {label}"), body: error.clone(), ..Default::default() });
                            self.app.set_error(Some(error));
                        }
                    }
                    Some(menus::Ask::Window("revertOriginal")) => self.revert.ask(&mut self.app),
                    Some(menus::Ask::Window("importMidi")) => self.midi_import.open(&self.app, &self.drums),
                    Some(menus::Ask::Window("sharedBase")) => self.shared_base.show_window(),
                    Some(menus::Ask::Window("addLane")) => self.add_lane.open(&mut self.app),
                    Some(menus::Ask::Window("timeSignatures")) => self.time_sig.open(&self.app),
                    Some(menus::Ask::Window("usedOnly")) => {
                        self.lane_options.used = if self.lane_options.used.is_some() { None } else { self.scene.as_ref().map(popovers::used_keys) };
                        self.token = None;
                    }
                    Some(menus::Ask::Window("collapseLayers")) => popovers::collapse_layers(&mut self.app, &self.lanes),
                    Some(menus::Ask::Window("undoRevert")) => {
                        if let Err(error) = self.app.undo_mapset_revert() {
                            self.app.set_error(Some(format!("Undo revert: {error}")));
                        }
                    }
                    Some(menus::Ask::Window("attachDrumStem")) => {
                        if let Some(file) = rfd::FileDialog::new().set_title("Attach drum stem").add_filter("Audio", &["wav", "ogg", "mp3", "flac"]).pick_file() {
                            self.app.load_drum_stem(file);
                        }
                    }
                    Some(menus::Ask::Window("clearDrumStem")) => self.app.clear_drum_stem(),
                    Some(menus::Ask::Window("songWaveform")) => self.view.show_waveform = !self.view.show_waveform,
                    Some(menus::Ask::Window("soundFirst")) => self.view.sound_first = !self.view.sound_first,
                    Some(menus::Ask::Window("fit")) => self.fit_timeline(&ctx),
                    Some(menus::Ask::Window("deleteActiveLane")) => {
                        // As Tauri's `deleteActiveLane`: at once without hits, else after a question.
                        // The scene's lane, so a lane the filter, Used only or a fold hides still goes.
                        let active = self.app.active_lane();
                        match self.scene.as_ref().and_then(|s| s.lanes.get(active)).map(|l| (l.source_key.clone(), l.name.clone(), l.hit_count, l.can_delete)) {
                            Some((key, name, hits, true)) => self.ask_delete(key, name, hits),
                            Some((key, ..)) => self.remove_lane(&key),
                            None => self.app.set_error(Some("No active lane to delete.".to_string())),
                        }
                    }
                    Some(menus::Ask::Window("openKeysoundProject")) => self.pick_and_open_keysound_project(),
                    Some(menus::Ask::Window("saveKeysoundProject")) => {
                        self.roll.run(&mut self.app, roll::Ask::Send(serde_json::json!({ "kind": "save_dawsuks" })));
                    }
                    Some(menus::Ask::Window("exportMidi")) => {
                        let suggested = self.app.document().and_then(|d| d.path.file_stem()).map(|s| format!("{}.mid", s.to_string_lossy())).unwrap_or_else(|| "hitsounds.mid".into());
                        if let Some(path) = rfd::FileDialog::new().set_title("Export MIDI").set_file_name(&suggested).add_filter("MIDI file", &["mid"]).save_file() {
                            match self.app.export_midi(&path) {
                                Ok(count) => toasts::show(toasts::Input { tone: "success", title: "MIDI exported".into(), body: format!("{count} notes written to {}.", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()), ..Default::default() }),
                                Err(error) => toasts::show(toasts::Input { tone: "error", title: "Export MIDI failed".into(), body: error, ..Default::default() }),
                            }
                        }
                    }
                    Some(menus::Ask::Window("importManiaHitsounds")) => {
                        if let Some(path) = rfd::FileDialog::new().set_title("Import mania hitsounds").add_filter("osu! difficulty", &["osu"]).pick_file() {
                            match self.app.import_mania_hitsound_diff(&path) {
                                Ok(report) => toasts::show(toasts::Input { tone: "success", title: "Mania hitsounds imported".into(), body: format!("Imported {} hits across {} lanes. Press Ctrl+Z to undo.", report.hits_imported, report.lanes_touched), ..Default::default() }),
                                Err(error) => toasts::show(toasts::Input { tone: "error", title: "Import mania hitsounds failed".into(), body: error, ..Default::default() }),
                            }
                        }
                    }
                    Some(menus::Ask::Window("reloadInOsu")) => self.spawn_osu_reload(),
                    Some(menus::Ask::Window("placeSoundSet")) => self.sound_sets.open_place(&self.app),
                    Some(menus::Ask::Window("saveSoundSet")) => self.sound_sets.open_save(),
                    Some(menus::Ask::Window("soundSetPlacement")) => self.sound_sets.open_placement(&self.app, self.scene.as_ref()),
                    Some(menus::Ask::Window(_)) => {}
                    None => {}
                }
        }
        let showing_start = self.app.document().is_none() || self.start.home;
        if !showing_start && self.start.has_thumbs() {
            self.start.clear_thumbs();
        }
        if showing_start {
            self.mixer_rect = None;
            self.panel_rects = (None, None);
            self.view.mixer = false;
            egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::palette().canvas)).show(ui, |ui| {
                if let Some(start::Ask::Preferences(tab)) = start::show(ui, &mut self.app, &mut self.start) {
                    self.prefs.show_tab(tab);
                }
            });
        } else {
        // The ribbon as Tauri's (`#editor-ribbon`): 43 px on the chrome colour, groups in black wells.
        egui::Panel::top("transport").exact_size(43.0).frame(egui::Frame::new().fill(chrome_fill).inner_margin(egui::Margin::symmetric(16, 0))).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let entered = chrome::well(ui, 32.0, |ui| drums::mode_bar(ui, &mut self.app, &mut self.drums, self.drum_view.as_ref(), &mut self.drum_ui, &mut self.keys_mode));
                if entered {
                    self.roll_for = None;
                }
                ui.add_space(8.0);
                if tools::show(ui, &mut self.app, self.scene.as_ref(), self.keys_mode, self.view.snap_group, &self.lanes, &mut self.lane_options, &mut self.centre) {
                    // Build the rows again on the next frame.
                    self.token = None;
                }
                if self.keys_mode {
                    ui.add_space(8.0);
                    chrome::well(ui, 32.0, |ui| {
                        let ghosts = chrome::pill(ui, chrome::Pill { font: 12.0, icon_size: 13.0, accent_border: true, ..chrome::Pill::new(Some("Layers"), "Ghosts", self.roll.ghosts) });
                        if ghosts.on_hover_text("The other tracks' notes, greyed").clicked() {
                            self.roll.ghosts = !self.roll.ghosts;
                        }
                        let lines = chrome::pill(ui, chrome::Pill { font: 12.0, icon_size: 13.0, accent_border: true, ..chrome::Pill::new(Some("ObjectLines"), "Object lines", self.roll.object_lines) });
                        if lines.on_hover_text("A line at each hit object").clicked() {
                            self.roll.object_lines = !self.roll.object_lines;
                        }
                        let typing_label = if self.roll.typing.enabled { format!("Typing {}", keysounds::typing_readout(&self.roll.typing)) } else { "Typing".to_string() };
                        let typing = chrome::pill(ui, chrome::Pill { font: 12.0, icon_size: 13.0, accent_border: true, ..chrome::Pill::new(Some("Keyboard"), &typing_label, self.roll.typing.enabled) });
                        if typing.on_hover_text("Musical Typing (Alt+K): A to ' play white keys, W E T Y U O P black keys; Z X octave, C V velocity").clicked() {
                            self.roll.typing.enabled = !self.roll.typing.enabled;
                            self.roll.held.clear();
                        }
                    });
                }
            });
        });
        // The status bar, with the hover hints for where the pointer is (Tauri `hintZoneFromTarget`).
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let inside = |r: Option<egui::Rect>| pointer.zip(r).is_some_and(|(p, r)| r.contains(p));
        let zone = if inside(self.mixer_rect) { "mixer" } else if inside(self.panel_rects.0) { "browser" } else if inside(self.panel_rects.1) { "inspector" } else if pointer.is_some() { "timeline" } else { "" };
        let zoom = 1.0 / self.view.ms_per_px;
        // The status bar as Tauri's: 32 px on #303036.
        let asked = egui::Panel::bottom("status").exact_size(32.0).frame(egui::Frame::new().fill(egui::Color32::from_rgb(48, 48, 54)).inner_margin(egui::Margin::symmetric(12, 0))).show(ui, |ui| status::show(ui, &mut self.app, self.scene.as_ref(), zone, zoom, &mut self.next_problem)).inner;
        match asked {
            Some(status::Ask::Zoom(value)) => self.view.ms_per_px = 1.0 / 10f64.powf(value),
            // Fit: the whole difficulty across the timeline's width.
            Some(status::Ask::Fit) => self.fit_timeline(&ctx),
            Some(status::Ask::Audio) => self.prefs.show_tab("audio"),
            None => {}
        }
        // View › Browser and View › Inspector fold their panels.
        let (mut show_browser, mut show_inspector) = (self.app.preferences().show_browser, self.app.preferences().show_inspector);
        // The side panels as Tauri's: 246 px on the panel colour with a 6 px dock grip on the canvas
        // colour towards the timeline, and a title row with its fold button.
        let grip_colour = theme::palette().canvas;
        let side = |left: i8, right: i8| egui::Frame::new().fill(theme::palette().panel).inner_margin(egui::Margin { left, right, top: 0, bottom: 0 });
        let browser_panel = egui::Panel::left("browser").exact_size(252.0).frame(side(8, 14)).show_collapsible(ui, &mut show_browser, |ui| {
            let r = ui.max_rect();
            ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(r.right() + 8.0, r.top()), egui::pos2(r.right() + 14.0, r.bottom())), 0.0, grip_colour);
            ui.add_space(0.0);
            if chrome::panel_title(ui, "Browser", "PanelLeft") {
                self.app.update_preferences(|p| p.show_browser = false);
                self.app.save_preferences();
            }
            browser::show(ui, &mut self.app, self.scene.as_ref(), &mut self.browser);
        });
        let inspector_panel = egui::Panel::right("inspector").exact_size(252.0).frame(side(18, 2)).show_collapsible(ui, &mut show_inspector, |ui| {
            let r = ui.max_rect();
            ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(r.left() - 18.0, r.top()), egui::pos2(r.left() - 12.0, r.bottom())), 0.0, grip_colour);
            // The title keeps Tauri's 12 px right margin; the list below runs to the panel's edge with
            // an always-shown scroll bar in the 15 px gutter, as Tauri's Inspector scrolls.
            egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 10, top: 0, bottom: 0 }).show(ui, |ui| {
                if chrome::panel_title(ui, "Inspector", "PanelRight") {
                    self.app.update_preferences(|p| p.show_inspector = false);
                    self.app.save_preferences();
                }
            });
            if self.keys_mode {
                egui::Panel::bottom("inspector-ks-foot").frame(egui::Frame::NONE).show(ui, |ui| {
                    roll::inspector_footer(ui, &mut self.app, &mut self.roll);
                });
            }
            let inner = ui.style().clone();
            let style = ui.style_mut();
            style.spacing.scroll = egui::style::ScrollStyle { bar_width: 9.0, bar_inner_margin: 12.0, bar_outer_margin: 1.0, dormant_background_opacity: 1.0, active_background_opacity: 1.0, interact_background_opacity: 1.0, dormant_handle_opacity: 1.0, active_handle_opacity: 1.0, interact_handle_opacity: 1.0, ..egui::style::ScrollStyle::solid() };
            style.visuals.extreme_bg_color = egui::Color32::from_gray(44);
            style.visuals.widgets.inactive.bg_fill = egui::Color32::from_gray(159);
            egui::ScrollArea::vertical().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible).show(ui, |ui| {
                ui.set_style(inner);
                if self.keys_mode {
                    roll::inspector(ui, &mut self.app, &mut self.roll, self.scene.as_ref().is_some_and(|s| s.snap));
                }
                // The map preview sits at the top of the Inspector while View › Map preview is on.
                if self.map_preview {
                    let (app, state, window) = (&self.app, &mut self.preview, &mut self.preview_window);
                    let top = ui.cursor().top();
                    inspector::collapsing(ui, "Map preview", true, |ui| {
                        if *window {
                            ui.label(egui::RichText::new("The map preview is in its own window.").color(theme::palette().secondary));
                            if inspector::button(ui, true, "Show it here").clicked() {
                                *window = false;
                            }
                        } else {
                            preview::show(ui, app, state, 176.0);
                            if ui.add_sized([ui.available_width(), 26.0], egui::Button::new("Open in its own window")).clicked() {
                                *window = true;
                            }
                        }
                    });
                    inspector::static_grip(ui, top);
                }
                match inspector::show(ui, &mut self.app, self.scene.as_ref(), &self.lanes, &mut self.inspector, self.keys_mode) {
                    Some(inspector::Ask::Generate) => self.generate.open(&self.app),
                    Some(inspector::Ask::NewDifficulty) => self.app.command("newDiff"),
                    Some(inspector::Ask::Copy) => {
                        if !self.app.is_busy()
                            && let Some(scene) = self.scene.as_ref()
                        {
                            self.copy = copy_dialog::CopyDialog::start(scene);
                        }
                    }
                    Some(inspector::Ask::MergeSettings) => self.inspector.open_merge_settings(&self.app),
                    None => {}
                }
            });
        });
        self.panel_rects = (browser_panel.map(|r| r.response.rect), inspector_panel.map(|r| r.response.rect));
        // A panel folded or opened from its own edge is kept, as the menu toggle keeps it.
        if (show_browser, show_inspector) != (self.app.preferences().show_browser, self.app.preferences().show_inspector) {
            self.app.update_preferences(|p| {
                p.show_browser = show_browser;
                p.show_inspector = show_inspector;
            });
            self.app.save_preferences();
        }
        self.view.mixer = self.mixer.open && self.app.preferences().show_controller;
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // The Base and difficulty strip above the timeline (Tauri `BaseDiffStrip`).
            if !self.keys_mode
                && let Some(scene) = self.scene.as_ref()
            {
                match strip::show(ui, scene, self.app.is_busy(), self.app.shared_base_enabled(), &self.strip_matched) {
                    Some(strip::Ask::Open(path)) => self.app.request_open(path),
                    Some(strip::Ask::Studio) => self.shared_base.show_window(),
                    // Tauri `captureBase`: ask first when a Base is already there, else capture and say how many moments.
                    Some(strip::Ask::Capture) if self.app.shared_base_status().has_base => self.shared_base.confirm(shared_base::Ask::Capture),
                    Some(strip::Ask::Capture) => toasts::show(match self.app.shared_base_capture_current() {
                        Ok(status) => toasts::Input { tone: "success", title: "Shared Base captured".into(), body: format!("{} moments saved to Base.", status.base_moment_count), ..Default::default() },
                        Err(error) => toasts::Input { tone: "error", title: "Shared Base".into(), body: error, ..Default::default() },
                    }),
                    // Tauri `applyBase(false)`: 5 ms leniency, the difficulty's overrides kept.
                    Some(strip::Ask::Apply) => toasts::show(match self.app.shared_base_apply_to_current(5.0, false) {
                        Ok(r) => toasts::Input { tone: "success", title: "Applied Base to this difficulty".into(), body: shared_base::apply_summary(r.applied_moments, r.skipped_overrides, r.unmatched_base_moments), ..Default::default() },
                        Err(error) => toasts::Input { tone: "error", title: "Apply Base".into(), body: error, ..Default::default() },
                    }),
                    Some(strip::Ask::ApplyAll) => self.shared_base.confirm(shared_base::Ask::ApplyAll),
                    None => {}
                }
            }
            let playhead = self.app.position_ms();
            // Follow the playhead while playing, and after a jump (go to time, first, last): page when
            // it leaves the visible part.
            let jumped = (playhead - self.last_playhead).abs() > 1.0;
            self.last_playhead = playhead;
            // Follow playhead (Playback › Follow playhead) pages while playing; a jump always shows.
            let width = f64::from(ui.available_width() - timeline::header_width(ctx.content_rect().width())) * self.view.ms_per_px;
            if self.centre && self.app.preferences().follow {
                // Centre (Tauri `centredStart`): the playhead stays in the middle; the view does not pan.
                self.view.start_ms = playhead - width / 2.0;
            } else if ((self.app.is_playing() && self.app.preferences().follow) || jumped)
                && (playhead > self.view.start_ms + width * 0.9 || playhead < self.view.start_ms)
            {
                self.view.start_ms = playhead - width * 0.1;
            }
            let snap = self.scene.as_ref().map(keysounds::SnapScene::of).unwrap_or_default();
            let draw_key = if self.keys_mode {
                let draw = dawsu_editor::tools::ToolKind::Draw.command().id;
                self.app.shortcuts().into_iter().find(|(id, _, _)| *id == draw).and_then(|s| s.2.first().cloned())
            } else {
                None
            };
            let keys = self.keys_mode.then_some(timeline::Keys { roll: &mut self.roll, snap: &snap, draw_key: draw_key.as_deref() });
            let area = ui.available_rect_before_wrap();
            let actions = timeline::show(ui, &self.app, &self.lanes, &self.song, &mut self.view, playhead, keys, self.graph.viewer(), &mut self.preview.skin);
            self.mixer_rect = self.view.mixer_rect;
            if let Some(mr) = self.mixer_rect {
                ui.scope_builder(egui::UiBuilder::new().max_rect(mr), |ui| {
                    ui.set_clip_rect(mr);
                    mixer::show(ui, &mut self.app, self.scene.as_ref(), &self.lanes, &mut self.mixer);
                });
            }
            // The overview row's header cell (timeline.rs: the header's width, the bottom 45 px).
            let cell = egui::Rect::from_min_max(egui::pos2(area.left(), area.bottom() - 45.0), egui::pos2(area.left() + timeline::header_width(ctx.content_rect().width()), area.bottom()));
            diagnostics::show(ui, &mut self.app, self.scene.as_ref(), &mut self.ribbon, cell, self.view.sound_first);
            // The problem strip's object ticks and view frame.
            self.inspector.view = (self.view.start_ms, f64::from(area.width() - timeline::header_width(ctx.content_rect().width())) * self.view.ms_per_px);

            for action in actions { match action {
                timeline::Action::Keys(ask) => self.roll.run(&mut self.app, ask),
                timeline::Action::OpenMixer => {
                    if !self.app.preferences().show_controller {
                        self.app.update_preferences(|pr| pr.show_controller = true);
                        self.app.save_preferences();
                    }
                    self.mixer.open();
                }
                timeline::Action::CloseMixer => self.mixer.open = false,
                timeline::Action::RampShape(shape) => self.app.set_ramp_shape(shape),
                timeline::Action::Seek(ms) => self.app.seek(ms),
                timeline::Action::Snap(divisor) => {
                    // The wheel keeps snap on or off and its mode, as the Tauri `stepWheelSnap` does.
                    if let Some((on, mode)) = self.app.document().map(|d| (d.composer.snap_enabled, d.composer.snap_mode)) {
                        self.app.set_snap_options(on, 1, divisor, mode);
                    }
                }
                timeline::Action::Command(id) => self.app.command(id),
                timeline::Action::RowHeight(height) => self.app.set_row_height(height),
                timeline::Action::AddLayer(row) => {
                    // As Tauri's lane `add_layer`: the lane becomes active, then Add numbered layer runs.
                    if !self.app.is_busy() {
                        self.app.set_active_lane(row);
                        self.app.command("addNumberedLayer");
                    }
                }
                timeline::Action::RemoveLane(key) => self.remove_lane(&key),
                timeline::Action::LaneMenu { row, at } => {
                    if let (Some(lane), Some(map)) = (self.lanes.rows.get(row), path.clone())
                        && !other_modal
                        && !self.app.is_busy()
                        && !self.app.is_stroke_open()
                    {
                        self.lane_menu.open = Some((lane_menu::Target { map, source_key: lane.source_key.clone() }, at));
                    }
                }
                timeline::Action::ToggleFolder(group) => {
                    let mut layout = self.app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
                    if !layout.collapsed_folders.remove(&group) {
                        layout.collapsed_folders.insert(group);
                    }
                    let saved = self.app.set_lane_layout(layout).and_then(|()| self.app.save_session());
                    if let Err(error) = saved {
                        self.app.set_error(Some(error));
                    }
                }
                timeline::Action::ToggleFamily(family) => {
                    // The fold is kept with the lane layout, as Tauri's `saveLaneLayout` keeps it.
                    let mut layout = self.app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
                    if !layout.collapsed_families.remove(&family) {
                        layout.collapsed_families.insert(family);
                    }
                    let saved = self.app.set_lane_layout(layout).and_then(|()| self.app.save_session());
                    if let Err(error) = saved {
                        self.app.set_error(Some(error));
                    }
                }
                timeline::Action::ToggleVst(row) => {
                    // As Tauri's `toggle_lane`: the drum map goes to the app first.
                    self.drums.sync_app(&mut self.app);
                    if let Err(error) = self.app.toggle_drum_vst_lane(row) {
                        self.app.set_error(Some(error));
                    }
                }
                timeline::Action::Pointer { phase, ms, row, x, y, right, clicks, visible_rows, value, volume_lanes } => {
                    // A held tool key takes its tool before the stroke starts, and gives it back once
                    // the stroke ends (Tauri `notifyStrokeStart`, `notifyStrokeEnd`).
                    if phase == dawsu_application::PointerPhase::Down {
                        self.stroke = true;
                        self.quasimode.stroke_start(&mut quasimode::AppHost { app: &mut self.app, dragging: true });
                    }
                    tools::pointer(&mut self.app, phase, ms, row, (x, y), right, clicks, ctx.input(|i| i.modifiers), (&visible_rows, &volume_lanes), value);
                    if matches!(phase, dawsu_application::PointerPhase::Up | dawsu_application::PointerPhase::Cancel) {
                        self.stroke = false;
                        self.quasimode.stroke_end(&mut quasimode::AppHost { app: &mut self.app, dragging: false });
                    }
                }
                timeline::Action::MomentVolume { ms, value, lanes } => {
                    self.app.set_moment_volume_at_scoped(ms, value, Some(&lanes));
                }
                timeline::Action::Activate(row) => self.app.set_active_lane(row),
                timeline::Action::Colour { colour_key, colour } => inspector::set_lane_colour(&mut self.app, &colour_key, colour, true),
                // Mute and solo toggle the lane as the Tauri lane headers do, then the rows show it.
                // Mute and solo the row's lanes together, as the Tauri lane headers do (`mix_lanes`).
                timeline::Action::Mute(keys) => mix(&mut self.app, &keys, "mute"),
                timeline::Action::Solo(keys) => mix(&mut self.app, &keys, "solo"),
                timeline::Action::DrumSetup(_) => self.drum_ui.setup = true,
                timeline::Action::AddLane => self.add_lane.open(&mut self.app),
                timeline::Action::ShowDefaultLanes => {
                    let shown = self.app.document().map(|d| d.path.clone()).ok_or_else(|| "Open a difficulty first.".to_string()).and_then(|map| self.app.show_default_skin_lanes(&map));
                    if let Err(error) = shown {
                        self.app.set_error(Some(error));
                    }
                }
                timeline::Action::Fit => self.fit_timeline(&ctx),
                timeline::Action::Toggle(id) => {
                    let on = menus::toggle(&self.app, id).unwrap_or(false);
                    menus::set_toggle(&mut self.app, id, !on);
                }
                timeline::Action::SongSolo(on) => self.app.set_song_solo(on),
                timeline::Action::StemButton => {
                    if self.app.has_drum_stem() {
                        self.app.toggle_monitor_stem();
                    } else {
                        self.stem_window.show();
                    }
                }
                timeline::Action::StepHit { row, ms } => {
                    self.app.toggle_step_hit(row, ms);
                }
                timeline::Action::DropSample { row, drag } => {
                    let lane = self.scene.as_ref().and_then(|s| s.lanes.get(row)).map(|l| (l.source_key.clone(), l.can_replace));
                    let map = self.app.document().map(|d| d.path.clone());
                    // The backend replaces the active lane's sample, so the lane under the drop is made active
                    // first, as Tauri's drop does.
                    if lane.as_ref().is_some_and(|(_, can_replace)| *can_replace) {
                        self.app.set_active_lane(row);
                    }
                    let set = match (map, browser::drop_action(&drag, lane.as_ref().map(|(k, c)| (k.as_str(), *c)))) {
                        (Some(map), Some(browser::SampleDrop::Mapset { lane, path })) => dawsu_application::presentation::assign_sample(&mut self.app, &map, &lane, std::path::PathBuf::from(path), true),
                        (Some(map), Some(browser::SampleDrop::Library { lane, root, path })) => dawsu_application::library::Location::new(root.clone(), std::path::PathBuf::from(path)).sample(Some(&root)).and_then(|s| dawsu_application::presentation::assign_sample(&mut self.app, &map, &lane, s, false)),
                        _ => Ok(()),
                    };
                    if let Err(error) = set {
                        self.app.set_error(Some(error));
                    }
                }
            } }
        });
        }

        if self.keys_mode || other_modal || self.palette.is_open() {
            self.lane_menu.open = None;
        }
        let rules = lane_menu::Ctx {
            busy: self.app.is_busy() || self.app.is_stroke_open(),
            drum_view: self.inspector.drums,
            selection: self.scene.as_ref().and_then(|s| s.selection.as_ref()).map_or(0, |s| s.count),
            lane_count: self.scene.as_ref().map_or(0, |s| s.lanes.len()),
        };
        if let Some((item, row)) = self.lane_menu.show(&ctx, &self.lanes, &rules, path.as_deref()) {
            self.lane_item(item, row);
        }
        let (renamed, deleted) = self.lane_menu.dialogs(&ctx, &mut self.app);
        if let Some((_, colour_key, name)) = renamed.filter(|(t, ..)| path.as_ref() == Some(&t.map)) {
            self.edit_layout(|layout| match name {
                Some(name) => _ = layout.lane_names.insert(colour_key, name),
                None => _ = layout.lane_names.remove(&colour_key),
            });
        }
        if let Some(target) = deleted.filter(|t| path.as_ref() == Some(&t.map)) {
            self.remove_lane(&target.source_key);
        }
        drums::windows(&ctx, &mut self.app, &mut self.drums, self.drum_view.as_ref(), self.scene.as_ref(), &mut self.drum_ui);
        export::window(&ctx, &mut self.app, &mut self.export);
        drum_detect::window(&ctx, &mut self.app, &mut self.drum_window);
        stems::window(&ctx, &mut self.app, &mut self.stem_window);
        graph_window::window(&ctx, &mut self.app, &mut self.graph);
        if std::mem::take(&mut self.drum_ui.bounce) {
            self.kit_bounce.show();
        }
        if std::mem::take(&mut self.drum_ui.advanced) {
            self.drum_vst.show();
        }
        drum_vst::window(&ctx, &mut self.app, &mut self.drums, &mut self.drum_vst);
        if std::mem::take(&mut self.roll.bounce) {
            self.key_bounce.show();
        }
        bounce::kit_window(&ctx, &mut self.app, &mut self.drums, &mut self.kit_bounce);
        prefs::window(&ctx, &mut self.app, &mut self.prefs, &self.update_state);
        self.add_lane.show(&ctx, &mut self.app);
        self.time_sig.show(&ctx, &mut self.app);
        if self.app.take_shortcut_open_request() {
            self.pick_and_open_map();
        }
        if self.app.take_shortcut_help() {
            self.prefs.show_tab("shortcuts");
        }
        match self.app.requested_edit() {
            Some("newDiff") => {
                self.app.take_requested_edit();
                self.inspector.open_new_difficulty(&self.app);
            }
            Some("openFolder") => {
                self.app.take_requested_edit();
                prefs::open_folder(&mut self.app, dawsu_application::folders::Folder::Map);
            }
            Some("openHitsoundFolder") => {
                self.app.take_requested_edit();
                prefs::open_folder(&mut self.app, dawsu_application::folders::Folder::Library);
            }
            Some("importOsz") => {
                self.app.take_requested_edit();
                self.pick_and_import_osz();
            }
            Some("reviewOutput") => {
                self.app.take_requested_edit();
                self.export.open = true;
            }
            _ => {}
        }
        self.inspector.dialogs(&ctx, &mut self.app);
        self.edit_dialog.show(&ctx, &mut self.app, self.scene.as_ref());
        self.copy.show(&ctx, &mut self.app);
        self.generate.show(&ctx, &mut self.app);
        sound_sets::show(&ctx, &mut self.app, &mut self.sound_sets);
        // The map preview in its own OS window; closing it brings the preview back to the Inspector.
        if self.preview_window && self.map_preview {
            let builder = egui::ViewportBuilder::default().with_title("Map preview").with_inner_size([560.0, 440.0]);
            let (app, state) = (&self.app, &mut self.preview);
            let closed = ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("map-preview"), builder, |ui, _| {
                egui::Frame::new().fill(theme::palette().panel).inner_margin(8).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    // As wide as the window lets the playfield be while the skin row still fits under it.
                    let fit = ((ui.available_height() - 80.0) / 0.75).max(120.0);
                    preview::show(ui, app, state, fit);
                });
                ui.ctx().input(|i| i.viewport().close_requested())
            });
            if closed {
                self.preview_window = false;
            }
        }
        self.toasts.ui(&ctx);
        revert::window(&ctx, &mut self.app, &mut self.revert);
        self.midi_import.show(&ctx, &mut self.app, &self.drums);
        let lane_names = shared_base::unique_lane_names(self.scene.iter().flat_map(|s| s.lanes.iter().map(|l| l.name.clone())));
        self.shared_base.show(&ctx, &mut self.app, &lane_names);
        let draw = dawsu_editor::tools::ToolKind::Draw.command().id;
        let draw_key = self.app.shortcuts().into_iter().find(|(id, _, _)| *id == draw).and_then(|s| s.2.first().cloned());
        quick_start::show(&ctx, &self.app, self.start.home, draw_key.as_deref(), &mut self.quick);
        bounce::keys_window(&ctx, &mut self.app, &mut self.roll, &mut self.key_bounce);
        let just_opened_picker = self.app.take_tool_picker_request();
        if just_opened_picker {
            self.tool_picker = ctx.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos())).or_else(|| Some(ctx.content_rect().center()));
        }
        if let Some(at) = self.tool_picker {
            let mut close = other_modal || showing_start || self.keys_mode || ctx.input(|i| i.key_pressed(egui::Key::Escape));
            let resp = egui::Area::new(egui::Id::unique("tool-picker"))
                .order(egui::Order::Foreground)
                .fixed_pos(at)
                .constrain(true)
                .show(&ctx, |ui| {
                    let p = theme::palette();
                    egui::Frame::popup(ui.style()).fill(p.panel).stroke(egui::Stroke::new(1.0, p.border)).show(ui, |ui| {
                        ui.set_min_width(120.0);
                        let current = self.app.tool();
                        for (tool, label) in tools::pills() {
                            if ui.selectable_label(current == tool, label).clicked() {
                                self.app.set_tool(tool);
                                close = true;
                            }
                        }
                    });
                });
            if !close
                && !just_opened_picker
                && ctx.input(|i| i.pointer.any_pressed())
                && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|pos| !resp.response.rect.contains(pos))
            {
                close = true;
            }
            if close {
                self.tool_picker = None;
            }
        }
        self.prompt_open = prompts::show(&ctx, &mut self.app, &mut self.prompt_cache);
        if self.keys_mode {
            roll::chord_window(&ctx, &mut self.app, &mut self.roll);
        }
        palette::show(&ctx, &mut self.app, &mut self.palette);
        if self.app.is_playing() || self.app.has_active_background_jobs() {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}
