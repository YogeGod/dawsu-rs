//! dawsu-native: dawsu! with a native egui UI, built beside the Tauri app until it covers every
//! feature (rust/DECISIONS.md ADR-002, ADR-003; rust/MAP.md). W0-1: open a map, see its hitsound
//! lanes, play it.
//!
//! `dawsu-native [path/to/map.osu]`

mod add_lane;
mod announce;
mod bounce;
mod chrome;
mod grid;
mod wave;
mod header;
mod icon_data;
mod browser;
mod closing;
mod colour;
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
mod jobs;
mod keysounds;
mod inspector;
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

use dawsu_application::Application;
use eframe::egui;
use std::path::PathBuf;
use std::time::Duration;

fn main() -> eframe::Result {
    let mut app = Application::new();
    if let Some(map) = std::env::args_os().nth(1) {
        app.request_open(PathBuf::from(map));
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("dawsu!").with_inner_size([1600.0, 900.0]),
        ..Default::default()
    };
    eframe::run_native("dawsu!", options, Box::new(|cc| {
        theme::apply(&cc.egui_ctx);
        theme::set_palette(&cc.egui_ctx, schemes::native_palette(&schemes::read()));
        // egui quits on Ctrl+Q by default, with no question about unsaved edits; the Tauri app
        // has no quit key.
        cc.egui_ctx.options_mut(|o| o.quit_shortcuts.clear());
        Ok(Box::new(Native { app: std::sync::Arc::new(std::sync::Mutex::new(app)), busy: jobs::BusySlot::default(), view: timeline::View::default(), lanes: timeline::Lanes::default(), song: timeline::Song::default(), rows_for: None, transport: transport::Transport::default(), last_playhead: 0.0, token: None, inspector: inspector::Inspector::default(), scene: None, palette: palette::Palette::default(), browser: browser::Browser::default(), drums: dawsu_application::drum_view::DrumView::for_editor(), drum_view: None, drum_rev: 0, drum_ui: drums::DrumUi::default(), keys_mode: false, roll: roll::Roll::default(), roll_for: None, mixer: mixer::Mixer::default(), mixer_rect: None, prompt_open: false, export: export::Export::default(), drum_window: drum_detect::DrumWindow::default(), stem_window: stems::StemWindow::default(), graph: graph_window::GraphWindow::default(), kit_bounce: bounce::KitBounce::default(), key_bounce: bounce::KeyBounce::default(), prefs: prefs::Prefs::default(), start: start::Start::default(), quick: quick_start::QuickStart::default(), closing: closing::Closing::default(), drum_vst: drum_vst::DrumVstWindow::default(), revert: revert::Revert::default(), next_problem: 0, panel_rects: Default::default(), ribbon: diagnostics::Ribbon::default(), map_preview: true, preview_window: false, preview: preview::Preview::default(), midi_import: midi_import::MidiImport::default(), centre: false, lane_options: popovers::LaneOptions::default(), shared_base: shared_base::SharedBase::default(), toasts: toasts::Stack::default(), add_lane: add_lane::AddLane::default(), time_sig: time_sig::TimeSignatures::default(), edit_dialog: edit_dialogs::EditDialog::default(), quasimode: quasimode::Quasimode::default(), stroke: false, writes: announce::Seen::default() }))
    }))
}

struct Native {
    /// The app, shared with the long jobs' threads (`jobs.rs`); `ui` locks it each frame.
    app: std::sync::Arc<std::sync::Mutex<Application>>,
    /// The long job running now, if any: the UI draws the busy screen until it is done.
    busy: jobs::BusySlot,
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
    /// Keysounds mode: the piano roll in the lanes' place, and the map its summary was read for.
    keys_mode: bool,
    roll: roll::Roll,
    roll_for: Option<PathBuf>,
    /// The bottom panel's Mixer tab, and where it was drawn last frame.
    mixer: mixer::Mixer,
    mixer_rect: Option<egui::Rect>,
    /// One of the editor's questions (Review Save, unsaved changes...) was open last frame.
    prompt_open: bool,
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
    /// View › Time signatures….
    time_sig: time_sig::TimeSignatures,
    /// Quantize…, Repeat…, Pattern stamp…, Edit range… and Scale by volume….
    edit_dialog: edit_dialogs::EditDialog,
    /// The hold-key tool quasimode, and whether a pointer stroke on the timeline is under way.
    quasimode: quasimode::Quasimode,
    stroke: bool,
    /// The toast a finished Save or Export write gets (Tauri `announceWrite`).
    writes: announce::Seen,
    /// Where the Browser and Inspector were drawn last frame (the status bar's hover hints).
    panel_rects: (Option<egui::Rect>, Option<egui::Rect>),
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

impl eframe::App for Native {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // While a long job holds the app, the busy screen is all there is (plan §3): the slot is
        // read first, so this frame never competes with the job for the lock.
        if let Some(busy) = self.busy.get() {
            jobs::busy_screen(ui, Some(&busy));
            return;
        }
        let shared = self.app.clone();
        let Some(mut guard) = jobs::try_lock(&shared) else {
            jobs::busy_screen(ui, None);
            return;
        };
        let app: &mut Application = &mut guard;
        let jobs = jobs::Jobs { shared: shared.clone(), busy: self.busy.clone() };
        app.poll();
        let closing = closing::guard(&ctx, &mut *app, &mut self.closing);
        let path = app.document().map(|d| d.path.clone());
        // Edits, undo and mutes change the view state: the lanes are read again when it does.
        // The scene (lanes, selection, snap, coverage) is built once per view state and shared.
        // A new map or an edit can change the drum rows (Tauri `sync_on_document_open` each tick).
        self.drums.sync_on_document_open(&mut *app);
        let token = app.view_state_token();
        if self.token != Some(token) || self.drum_rev != self.drums.revision() {
            self.drum_rev = self.drums.revision();
            self.scene = dawsu_application::view::snapshot_view(&*app, true).scene;
            // The drum rows decorate the scene as the Tauri `DrumView::decorate` does.
            let keys: Vec<(String, String)> = self.scene.as_ref().map(|s| s.lanes.iter().map(|l| (l.key.clone(), l.source_key.clone())).collect()).unwrap_or_default();
            let decorated = self.scene.as_ref().and_then(|s| self.drums.build_decorated_view(&*app, Some((s.lane_order.as_slice(), keys.as_slice()))));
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
        }
        self.token = Some(token);
        let lazer = app.document().is_some_and(|d| dawsu_application::osu_link::is_lazer_external_edit_path(&d.path));
        self.writes.frame(announce::View { status: app.status().to_string(), error: app.error().is_some(), dirty: app.is_dirty(), has_map: app.document().is_some(), lazer });
        if path != self.rows_for {
            self.song = timeline::song(&*app);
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
        self.inspector.drums = self.drum_view.as_ref().is_some_and(|v| v.enabled);
        // The waveform arrives after the map opens: refresh the song row when it does.
        if self.song.peaks.len() != app.active_waveform().len() {
            self.song = timeline::song(&*app);
        }
        // Keys run the editor's keymap (the Tauri app's shortcuts: tools 1-4, Delete, Ctrl+Z, Space...),
        // except while the time readout holds typed text.
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::K)) {
            self.palette.open();
        }
        // Keysounds mode reads its summary on entry and again for another map.
        if self.keys_mode && self.roll_for != path {
            self.roll_for = path.clone();
            if path.is_some() {
                self.roll.refresh(&mut *app);
            }
        }
        let keys_free = app.document().is_some() && !transport::typing(&self.transport) && !self.palette.is_open() && !self.drum_ui.modal() && !stems::modal(&self.stem_window) && !self.graph.modal() && !bounce::modal(&self.kit_bounce, &self.key_bounce) && !self.prefs.open && !self.revert.modal() && !self.midi_import.is_open() && !self.add_lane.open && !self.time_sig.open && !self.edit_dialog.is_open() && !self.start.home && !closing && !self.prompt_open && !ctx.egui_wants_keyboard_input();
        // Arrow and page keys over the Mixer step its faders; the timeline does not get them.
        // Keys over a floating window (the node graph, Export, Drum detection, a menu) belong to it,
        // not the timeline behind it; Space still plays.
        let over_graph = ctx.input(|i| i.pointer.hover_pos()).and_then(|p| ctx.layer_id_at(p)).is_some_and(|layer| layer.order != egui::Order::Background);
        let over_mixer = self.mixer.open && ctx.input(|i| i.pointer.hover_pos()).zip(self.mixer_rect).is_some_and(|(p, r)| r.contains(p));
        // A menu, window or the loss of focus ends a held tool key (Tauri `quasimode.cancel`).
        if self.quasimode.is_active() && (!keys_free || !ctx.input(|i| i.focused)) {
            self.quasimode.cancel(&mut quasimode::AppHost { app: &mut *app, dragging: self.stroke }, true);
        }
        if keys_free && self.keys_mode && !over_graph {
            // Plain 1 to 4 are the tool quasimode here too (Tauri `keysoundsToolKey`); every other key
            // stays with Keysounds mode.
            let now = ctx.input(|i| i.time) * 1000.0;
            let tool_keys = quasimode::build_tool_key_map(&app.shortcuts());
            let digits: Vec<(egui::Key, bool, bool, egui::Modifiers)> = ctx.input(|i| i.events.iter().filter_map(|e| match e {
                egui::Event::Key { key: key @ (egui::Key::Num1 | egui::Key::Num2 | egui::Key::Num3 | egui::Key::Num4), pressed, repeat, modifiers, .. }
                    if !*pressed || !(modifiers.ctrl || modifiers.command || modifiers.shift || modifiers.alt) => Some((*key, *pressed, *repeat, *modifiers)),
                _ => None,
            }).collect());
            let mut host = quasimode::AppHost { app: &mut *app, dragging: self.stroke };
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
            keysound_keys(&ctx, &mut *app, &mut self.roll);
        } else if keys_free {
            // Tool keys: a tap picks the tool, a hold picks it until release (Tauri's quasimodes).
            let now = ctx.input(|i| i.time) * 1000.0;
            let tool_keys = quasimode::build_tool_key_map(&app.shortcuts());
            let key_events: Vec<(egui::Key, bool, bool, egui::Modifiers)> = ctx.input(|i| i.events.iter().filter_map(|e| match e {
                // Key-ups always end a held key, wherever the pointer is (Tauri listens on the window).
                egui::Event::Key { key, pressed, repeat, modifiers, .. } if !over_graph || !*pressed => Some((*key, *pressed, *repeat, *modifiers)),
                _ => None,
            }).collect());
            let mut host = quasimode::AppHost { app: &mut *app, dragging: self.stroke };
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
            let armed = app.tap_recording_armed();
            let taps: Vec<usize> = ctx.input(|i| i.events.iter().filter_map(|e| match e {
                egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } if !over_graph => input::tap_slot(*key, *modifiers, armed),
                _ => None,
            }).collect());
            let visible: Vec<usize> = self.lanes.header.iter().filter_map(|h| match h { lanes::HeaderRow::Lane(i) => Some(self.lanes.rows[*i].scene_row), _ => None }).collect();
            for slot in taps {
                if let Some(&row) = visible.get(slot) {
                    app.tap_lane(row);
                }
            }
            let presses: Vec<_> = presses.into_iter().filter(|chord| !(armed && input::tap_slot_chord(chord))).collect();
            // N and Shift+N step through the Coverage review's issues (Tauri handles them before the keymap).
            let coverage_step = ctx.input(|i| i.events.iter().find_map(|e| match e {
                egui::Event::Key { key: egui::Key::N, pressed: true, modifiers, .. } if !over_graph && !(modifiers.ctrl || modifiers.alt || modifiers.command) => Some(!modifiers.shift),
                _ => None,
            }));
            if let (Some(forward), Some(scene)) = (coverage_step, self.scene.as_ref()) {
                coverage::step_playhead(&mut *app, scene, self.inspector.coverage_filter, forward);
            }
            for chord in presses.into_iter().filter(|chord| coverage_step.is_none() || chord.key != dawsu_editor::keys::Key::N) {
                app.key(chord);
            }
        }

        // The header row as Tauri's (`header.rs`): mark, menus, map chip, transport, Export…, Save, panels.
        let chrome_fill = theme::palette().chrome;
        let used_only = self.lane_options.used.is_some();
        let selection_time = self.scene.as_ref().and_then(|s| s.selection.as_ref()).filter(|s| s.count > 0).map(|s| transport::osu_timestamp(s.start));
        let mut header_right = header::Right::default();
        let asked = egui::Panel::top("menu").exact_size(52.0).frame(egui::Frame::new().fill(chrome_fill).inner_margin(egui::Margin::symmetric(16, 0))).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                header::brand(ui);
                ui.add_space(12.0);
                chrome::divider(ui);
                ui.add_space(12.0);
                let asked = egui::Frame::new().fill(theme::palette().panel).corner_radius(6).inner_margin(egui::Margin::symmetric(6, 0)).show(ui, |ui| {
                    ui.set_height(32.0);
                    // As wide as its six menus, as Tauri's 280 px menu pill.
                    ui.set_max_width(268.0);
                    ui.spacing_mut().item_spacing.x = 6.0;
                    egui::MenuBar::new().ui(ui, |ui| menus::show(ui, &mut *app, used_only)).inner
                }).inner;
                ui.add_space(12.0);
                header::map_chip(ui, &mut *app, self.scene.as_ref());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    header_right = header::right(ui, &mut *app, &mut self.mixer.open);
                    // The transport sits in the middle of the room left, as Tauri centres it.
                    ui.add_space(((ui.available_width() - 562.0) / 2.0).max(8.0));
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add_space(((ui.available_width() - 562.0) / 2.0).max(0.0));
                        transport::show(ui, &mut *app, &mut self.transport, selection_time.as_deref());
                    });
                });
                asked
            }).inner
        }).inner;
        if header_right.export {
            self.export.open = true;
        }
        {
                match asked {
                    Some(menus::Ask::OpenMap) => {
                        if let Some(map) = rfd::FileDialog::new().add_filter("osu! difficulty", &["osu"]).pick_file() {
                            app.request_open(map);
                        }
                    }
                    Some(menus::Ask::Palette) => self.palette.open(),
                    Some(menus::Ask::Window("drumDetection")) => self.drum_window.open = true,
                    Some(menus::Ask::Window("separateDrumsAi")) => self.stem_window.show(),
                    Some(menus::Ask::Window("nodeGraph")) => self.graph.show(),
                    // View › Map preview: on or off for this window only, as Tauri keeps it.
                    Some(menus::Ask::Window("mapPreview")) => self.map_preview = !self.map_preview,
                    Some(menus::Ask::Window("preferences")) => self.prefs.show(),
                    Some(menus::Ask::Window("folders")) => self.prefs.show_tab("folders"),
                    Some(menus::Ask::Window("startScreen")) => self.start.home = true,
                    Some(menus::Ask::Window("export")) => self.export.open = true,
                    Some(menus::Ask::Window("quickStart")) => self.quick.open(),
                    Some(menus::Ask::Window("audioOutput")) => self.prefs.show_tab("audio"),
                    Some(menus::Ask::Window("keysounds")) => self.keys_mode = true,
                    Some(menus::Ask::Window("drumMap")) => self.drum_ui.setup = true,
                    Some(menus::Ask::Window("copyHitsounds")) => self.export.open = true,
                    Some(menus::Ask::Window("openFromOsu")) => {
                        let songs = Some(app.preferences().songs_folder.clone()).filter(|s| !s.as_os_str().is_empty());
                        match dawsu_application::osu_link::find_open_osu_map(songs.as_deref()) {
                            Ok(map) => app.request_open(map),
                            Err(error) => app.set_status(format!("Open from osu!: {error}")),
                        }
                    }
                    Some(menus::Ask::Window("openCrashLogs")) => {
                        let folder = dawsu_application::folders::Folder::CrashLogs;
                        if let Err(error) = folder.resolve(None, None, &dawsu_application::data_folder(), None).and_then(|path| folder.open(&path)) {
                            toasts::show(toasts::Input { tone: "error", title: "Could not open crash log folder".into(), body: error.clone(), ..Default::default() });
                            app.set_error(Some(format!("Could not open crash log folder: {error}")));
                        }
                    }
                    Some(menus::Ask::Window(id @ ("helpWiki" | "helpFaq" | "helpBugReport"))) => {
                        use dawsu_application::folders::HelpLink;
                        let (link, label) = match id { "helpWiki" => (HelpLink::Wiki, "Wiki"), "helpFaq" => (HelpLink::Faq, "FAQ"), _ => (HelpLink::BugReport, "Bug Report") };
                        if let Err(error) = dawsu_application::folders::open_external_url(link.url()) {
                            // Tauri `openHelpLink`: the status says it and a toast too.
                            toasts::show(toasts::Input { tone: "error", title: format!("Could not open {label}"), body: error.clone(), ..Default::default() });
                            app.set_error(Some(error));
                        }
                    }
                    Some(menus::Ask::Window("revertOriginal")) => self.revert.ask(&mut *app),
                    Some(menus::Ask::Window("importMidi")) => self.midi_import.open(&*app, &self.drums),
                    Some(menus::Ask::Window("sharedBase")) => self.shared_base.show_window(),
                    Some(menus::Ask::Window("addLane")) => self.add_lane.open(&mut *app),
                    Some(menus::Ask::Window("timeSignatures")) => self.time_sig.open(&*app),
                    Some(menus::Ask::Window("usedOnly")) => {
                        self.lane_options.used = if self.lane_options.used.is_some() { None } else { self.scene.as_ref().map(popovers::used_keys) };
                        self.token = None;
                    }
                    Some(menus::Ask::Window("collapseLayers")) => popovers::collapse_layers(&mut *app, &self.lanes),
                    Some(menus::Ask::Window("undoRevert")) => {
                        if let Err(error) = app.undo_mapset_revert() {
                            app.set_error(Some(format!("Undo revert: {error}")));
                        }
                    }
                    Some(menus::Ask::Window("attachDrumStem")) => {
                        if let Some(file) = rfd::FileDialog::new().set_title("Attach drum stem").add_filter("Audio", &["wav", "ogg", "mp3", "flac"]).pick_file() {
                            app.load_drum_stem(file);
                        }
                    }
                    Some(menus::Ask::Window("clearDrumStem")) => app.clear_drum_stem(),
                    Some(menus::Ask::Window(_)) => {}
                    None => {}
                }
        }
        // The ribbon as Tauri's (`#editor-ribbon`): 43 px on the chrome colour, groups in black wells.
        egui::Panel::top("transport").exact_size(43.0).frame(egui::Frame::new().fill(chrome_fill).inner_margin(egui::Margin::symmetric(16, 0))).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let entered = chrome::well(ui, 32.0, |ui| drums::mode_bar(ui, &mut *app, &mut self.drums, self.drum_view.as_ref(), &mut self.drum_ui, &mut self.keys_mode, &jobs));
                if entered {
                    self.roll_for = None;
                }
                ui.add_space(12.0);
                if tools::show(ui, &mut *app, self.scene.as_ref(), self.keys_mode, self.view.snap_group, &self.lanes, &mut self.lane_options, &mut self.centre) {
                    // Build the rows again on the next frame.
                    self.token = None;
                }
                if self.keys_mode {
                    ui.separator();
                    ui.toggle_value(&mut self.roll.ghosts, "Ghosts").on_hover_text("The other tracks' notes, greyed");
                    ui.toggle_value(&mut self.roll.object_lines, "Object lines").on_hover_text("A line at each hit object");
                    let typing = if self.roll.typing.enabled { format!("Typing {}", keysounds::typing_readout(&self.roll.typing)) } else { "Typing".to_string() };
                    if ui.selectable_label(self.roll.typing.enabled, typing).on_hover_text("Musical Typing (Alt+K): A to ' play white keys, W E T Y U O P black keys; Z X octave, C V velocity").clicked() {
                        self.roll.typing.enabled = !self.roll.typing.enabled;
                        self.roll.held.clear();
                    }
                }
            });
        });
        // The status bar, with the hover hints for where the pointer is (Tauri `hintZoneFromTarget`).
        let pointer = ctx.input(|i| i.pointer.hover_pos());
        let inside = |r: Option<egui::Rect>| pointer.zip(r).is_some_and(|(p, r)| r.contains(p));
        let zone = if inside(self.mixer_rect) { "mixer" } else if inside(self.panel_rects.0) { "browser" } else if inside(self.panel_rects.1) { "inspector" } else if pointer.is_some() { "timeline" } else { "" };
        let zoom = 1.0 / self.view.ms_per_px;
        // The status bar as Tauri's: 32 px on #303036.
        let asked = egui::Panel::bottom("status").exact_size(32.0).frame(egui::Frame::new().fill(egui::Color32::from_rgb(48, 48, 54)).inner_margin(egui::Margin::symmetric(12, 0))).show(ui, |ui| status::show(ui, &mut *app, self.scene.as_ref(), zone, zoom, &mut self.next_problem)).inner;
        match asked {
            Some(status::Ask::Zoom(value)) => self.view.ms_per_px = 1.0 / 10f64.powf(value),
            // Fit: the whole difficulty across the timeline's width.
            Some(status::Ask::Fit) => {
                let width = f64::from(ctx.content_rect().width() - timeline::header_width(ctx.content_rect().width()) - if app.preferences().show_browser { 240.0 } else { 0.0 } - if app.preferences().show_inspector { 290.0 } else { 0.0 }).max(200.0);
                self.view.start_ms = 0.0;
                self.view.ms_per_px = app.duration_ms().max(1000.0) / width;
            }
            Some(status::Ask::Audio) => self.prefs.show_tab("audio"),
            None => {}
        }
        // View › Browser and View › Inspector fold their panels.
        let (mut show_browser, mut show_inspector) = (app.preferences().show_browser, app.preferences().show_inspector);
        // The side panels as Tauri's: 246 px on the panel colour with a 6 px dock grip on the canvas
        // colour towards the timeline, and a title row with its fold button.
        let grip_colour = theme::palette().canvas;
        let side = |left: i8, right: i8| egui::Frame::new().fill(theme::palette().panel).inner_margin(egui::Margin { left, right, top: 0, bottom: 0 });
        let browser_panel = egui::Panel::left("browser").exact_size(252.0).frame(side(8, 14)).show_collapsible(ui, &mut show_browser, |ui| {
            let r = ui.max_rect();
            ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(r.right() + 8.0, r.top()), egui::pos2(r.right() + 14.0, r.bottom())), 0.0, grip_colour);
            ui.add_space(0.0);
            if chrome::panel_title(ui, "Browser", "PanelLeft") {
                app.update_preferences(|p| p.show_browser = false);
                app.save_preferences();
            }
            browser::show(ui, &mut *app, self.scene.as_ref(), &mut self.browser);
        });
        let inspector_panel = egui::Panel::right("inspector").exact_size(252.0).frame(side(18, 2)).show_collapsible(ui, &mut show_inspector, |ui| {
            let r = ui.max_rect();
            ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(r.left() - 18.0, r.top()), egui::pos2(r.left() - 12.0, r.bottom())), 0.0, grip_colour);
            // The title keeps Tauri's 12 px right margin; the list below runs to the panel's edge with
            // an always-shown scroll bar in the 15 px gutter, as Tauri's Inspector scrolls.
            egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 10, top: 0, bottom: 0 }).show(ui, |ui| {
                if chrome::panel_title(ui, "Inspector", "PanelRight") {
                    app.update_preferences(|p| p.show_inspector = false);
                    app.save_preferences();
                }
            });
            let inner = ui.style().clone();
            let style = ui.style_mut();
            style.spacing.scroll = egui::style::ScrollStyle { bar_width: 9.0, bar_inner_margin: 12.0, bar_outer_margin: 1.0, dormant_background_opacity: 1.0, active_background_opacity: 1.0, interact_background_opacity: 1.0, dormant_handle_opacity: 1.0, active_handle_opacity: 1.0, interact_handle_opacity: 1.0, ..egui::style::ScrollStyle::solid() };
            style.visuals.extreme_bg_color = egui::Color32::from_gray(44);
            style.visuals.widgets.inactive.bg_fill = egui::Color32::from_gray(159);
            egui::ScrollArea::vertical().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible).show(ui, |ui| {
                ui.set_style(inner);
                if self.keys_mode {
                    roll::inspector(ui, &mut *app, &mut self.roll, self.scene.as_ref().is_some_and(|s| s.snap), &jobs);
                }
                // The map preview sits at the top of the Inspector while View › Map preview is on.
                if self.map_preview {
                    let (app, state, window) = (&*app, &mut self.preview, &mut self.preview_window);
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
                }
                inspector::show(ui, &mut *app, self.scene.as_ref(), &self.lanes, &mut self.inspector, self.keys_mode);
            });
        });
        self.panel_rects = (browser_panel.map(|r| r.response.rect), inspector_panel.map(|r| r.response.rect));
        // A panel folded or opened from its own edge is kept, as the menu toggle keeps it.
        if (show_browser, show_inspector) != (app.preferences().show_browser, app.preferences().show_inspector) {
            app.update_preferences(|p| {
                p.show_browser = show_browser;
                p.show_inspector = show_inspector;
            });
            app.save_preferences();
        }
        self.mixer_rect = None;
        if self.mixer.open {
            let panel = egui::Panel::bottom("mixer").resizable(true).default_size(250.0).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(if self.keys_mode { "Velocity" } else { "Volume" }).on_hover_text("The lane in this panel").clicked() {
                        self.mixer.open = false;
                    }
                    let _ = ui.add(egui::Button::selectable(true, "Mixer"));
                });
                mixer::show(ui, &mut *app, self.scene.as_ref(), &self.lanes, &mut self.mixer, &jobs);
            });
            self.mixer_rect = Some(panel.response.rect);
        }
        self.view.mixer = self.mixer.open;
        // No difficulty open, or File › Start screen: the start screen in the timeline's place.
        if app.document().is_none() || self.start.home {
            egui::CentralPanel::default().show(ui, |ui| {
                if let Some(start::Ask::Preferences(tab)) = start::show(ui, &mut *app, &mut self.start) {
                    self.prefs.show_tab(tab);
                }
            });
        } else {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // The Base and difficulty strip above the timeline (Tauri `BaseDiffStrip`).
            if !self.keys_mode
                && let Some(scene) = self.scene.as_ref()
            {
                match strip::show(ui, scene, app.is_busy(), app.shared_base_enabled()) {
                    Some(strip::Ask::Open(path)) => app.request_open(path),
                    Some(strip::Ask::Studio) => self.shared_base.show_window(),
                    // Tauri `captureBase`: ask first when a Base is already there, else capture and say how many moments.
                    Some(strip::Ask::Capture) if app.shared_base_status().has_base => self.shared_base.confirm(shared_base::Ask::Capture),
                    Some(strip::Ask::Capture) => toasts::show(match app.shared_base_capture_current() {
                        Ok(status) => toasts::Input { tone: "success", title: "Shared Base captured".into(), body: format!("{} moments saved to Base.", status.base_moment_count), ..Default::default() },
                        Err(error) => toasts::Input { tone: "error", title: "Shared Base".into(), body: error, ..Default::default() },
                    }),
                    // Tauri `applyBase(false)`: 5 ms leniency, the difficulty's overrides kept.
                    Some(strip::Ask::Apply) => toasts::show(match app.shared_base_apply_to_current(5.0, false) {
                        Ok(r) => toasts::Input { tone: "success", title: "Applied Base to this difficulty".into(), body: shared_base::apply_summary(r.applied_moments, r.skipped_overrides, r.unmatched_base_moments), ..Default::default() },
                        Err(error) => toasts::Input { tone: "error", title: "Apply Base".into(), body: error, ..Default::default() },
                    }),
                    Some(strip::Ask::ApplyAll) => self.shared_base.confirm(shared_base::Ask::ApplyAll),
                    None => {}
                }
            }
            let playhead = app.position_ms();
            // Follow the playhead while playing, and after a jump (go to time, first, last): page when
            // it leaves the visible part.
            let jumped = (playhead - self.last_playhead).abs() > 1.0;
            self.last_playhead = playhead;
            // Follow playhead (Playback › Follow playhead) pages while playing; a jump always shows.
            let width = f64::from(ui.available_width() - timeline::header_width(ctx.content_rect().width())) * self.view.ms_per_px;
            if self.centre && app.preferences().follow {
                // Centre (Tauri `centredStart`): the playhead stays in the middle; the view does not pan.
                self.view.start_ms = playhead - width / 2.0;
            } else if ((app.is_playing() && app.preferences().follow) || jumped)
                && (playhead > self.view.start_ms + width * 0.9 || playhead < self.view.start_ms)
            {
                self.view.start_ms = playhead - width * 0.1;
            }
            let snap = self.scene.as_ref().map(keysounds::SnapScene::of).unwrap_or_default();
            let draw_key = if self.keys_mode {
                let draw = dawsu_editor::tools::ToolKind::Draw.command().id;
                app.shortcuts().into_iter().find(|(id, _, _)| *id == draw).and_then(|s| s.2.first().cloned())
            } else {
                None
            };
            let keys = self.keys_mode.then_some(timeline::Keys { roll: &mut self.roll, snap: &snap, draw_key: draw_key.as_deref() });
            let area = ui.available_rect_before_wrap();
            let actions = timeline::show(ui, &*app, &self.lanes, &self.song, &mut self.view, playhead, keys, self.graph.viewer());
            // The overview row's header cell (timeline.rs: the header's width, the bottom 45 px).
            let cell = egui::Rect::from_min_max(egui::pos2(area.left(), area.bottom() - 45.0), egui::pos2(area.left() + timeline::header_width(ctx.content_rect().width()), area.bottom()));
            diagnostics::show(ui, &mut *app, self.scene.as_ref(), &mut self.ribbon, cell);
            // The problem strip's object ticks and view frame.
            self.inspector.view = (self.view.start_ms, f64::from(area.width() - timeline::header_width(ctx.content_rect().width())) * self.view.ms_per_px);

            for action in actions { match action {
                timeline::Action::Keys(ask) => self.roll.run(&mut *app, ask),
                timeline::Action::OpenMixer => self.mixer.open(),
                timeline::Action::RampShape(shape) => app.set_ramp_shape(shape),
                timeline::Action::Seek(ms) => app.seek(ms),
                timeline::Action::Snap(divisor) => {
                    // The wheel keeps snap on or off and its mode, as the Tauri `stepWheelSnap` does.
                    if let Some((on, mode)) = app.document().map(|d| (d.composer.snap_enabled, d.composer.snap_mode)) {
                        app.set_snap_options(on, 1, divisor, mode);
                    }
                }
                timeline::Action::Command(id) => app.command(id),
                timeline::Action::RowHeight(height) => app.set_row_height(height),
                timeline::Action::AddLayer(row) => {
                    // As Tauri's lane `add_layer`: the lane becomes active, then Add numbered layer runs.
                    if !app.is_busy() {
                        app.set_active_lane(row);
                        app.command("addNumberedLayer");
                    }
                }
                timeline::Action::RemoveLane(key) => {
                    let found = app.document().and_then(|d| {
                        let lane = d.composer.hitsounds().lanes().iter().find(|l| dawsu_application::presentation::scene_lane_key(&l.identity) == key)?.identity.clone();
                        Some((d.path.clone(), lane, d.composer.history.version()))
                    });
                    let result = found.ok_or_else(|| "A chosen lane no longer exists. Pick the lanes again.".to_string()).and_then(|(map, lane, revision)| app.delete_lane(&map, &lane, revision));
                    if let Err(error) = result {
                        app.set_error(Some(error));
                    }
                }
                timeline::Action::ToggleFolder(group) => {
                    let mut layout = app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
                    if !layout.collapsed_folders.remove(&group) {
                        layout.collapsed_folders.insert(group);
                    }
                    let saved = app.set_lane_layout(layout).and_then(|()| app.save_session());
                    if let Err(error) = saved {
                        app.set_error(Some(error));
                    }
                }
                timeline::Action::ToggleFamily(family) => {
                    // The fold is kept with the lane layout, as Tauri's `saveLaneLayout` keeps it.
                    let mut layout = app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
                    if !layout.collapsed_families.remove(&family) {
                        layout.collapsed_families.insert(family);
                    }
                    let saved = app.set_lane_layout(layout).and_then(|()| app.save_session());
                    if let Err(error) = saved {
                        app.set_error(Some(error));
                    }
                }
                timeline::Action::ToggleVst(row) => {
                    // As Tauri's `toggle_lane`: the drum map goes to the app first.
                    self.drums.sync_app(&mut *app);
                    if let Err(error) = app.toggle_drum_vst_lane(row) {
                        app.set_error(Some(error));
                    }
                }
                timeline::Action::Pointer { phase, ms, row, x, y, right, clicks, visible_rows, value, volume_lanes } => {
                    // A held tool key takes its tool before the stroke starts, and gives it back once
                    // the stroke ends (Tauri `notifyStrokeStart`, `notifyStrokeEnd`).
                    if phase == dawsu_application::PointerPhase::Down {
                        self.stroke = true;
                        self.quasimode.stroke_start(&mut quasimode::AppHost { app: &mut *app, dragging: true });
                    }
                    tools::pointer(&mut *app, phase, ms, row, (x, y), right, clicks, ctx.input(|i| i.modifiers), (&visible_rows, &volume_lanes), value);
                    if matches!(phase, dawsu_application::PointerPhase::Up | dawsu_application::PointerPhase::Cancel) {
                        self.stroke = false;
                        self.quasimode.stroke_end(&mut quasimode::AppHost { app: &mut *app, dragging: false });
                    }
                }
                timeline::Action::MomentVolume { ms, value, lanes } => {
                    app.set_moment_volume_at_scoped(ms, value, Some(&lanes));
                }
                timeline::Action::Activate(row) => app.set_active_lane(row),
                timeline::Action::Colour { colour_key, colour } => inspector::set_lane_colour(&mut *app, &colour_key, colour, true),
                // Mute and solo toggle the lane as the Tauri lane headers do, then the rows show it.
                // Mute and solo the row's lanes together, as the Tauri lane headers do (`mix_lanes`).
                timeline::Action::Mute(keys) => mix(&mut *app, &keys, "mute"),
                timeline::Action::Solo(keys) => mix(&mut *app, &keys, "solo"),
                timeline::Action::DrumSetup(_) => self.drum_ui.setup = true,
                timeline::Action::AddLane => self.add_lane.open(&mut *app),
                timeline::Action::ShowDefaultLanes => {
                    let shown = app.document().map(|d| d.path.clone()).ok_or_else(|| "Open a difficulty first.".to_string()).and_then(|map| app.show_default_skin_lanes(&map));
                    if let Err(error) = shown {
                        app.set_error(Some(error));
                    }
                }
                timeline::Action::Fit => {
                    let width = f64::from(ctx.content_rect().width() - timeline::header_width(ctx.content_rect().width()) - if app.preferences().show_browser { 240.0 } else { 0.0 } - if app.preferences().show_inspector { 290.0 } else { 0.0 }).max(200.0);
                    self.view.start_ms = 0.0;
                    self.view.ms_per_px = app.duration_ms().max(1000.0) / width;
                }
                timeline::Action::Toggle(id) => {
                    let on = menus::toggle(&*app, id).unwrap_or(false);
                    menus::set_toggle(&mut *app, id, !on);
                }
                timeline::Action::StepHit { row, ms } => {
                    app.toggle_step_hit(row, ms);
                }
                timeline::Action::DropSample { row, drag } => {
                    let lane = self.scene.as_ref().and_then(|s| s.lanes.get(row)).map(|l| (l.source_key.clone(), l.can_replace));
                    let map = app.document().map(|d| d.path.clone());
                    // The backend replaces the active lane's sample, so the lane under the drop is made active
                    // first, as Tauri's drop does.
                    if lane.as_ref().is_some_and(|(_, can_replace)| *can_replace) {
                        app.set_active_lane(row);
                    }
                    let set = match (map, browser::drop_action(&drag, lane.as_ref().map(|(k, c)| (k.as_str(), *c)))) {
                        (Some(map), Some(browser::SampleDrop::Mapset { lane, path })) => dawsu_application::presentation::assign_sample(&mut *app, &map, &lane, std::path::PathBuf::from(path), true),
                        (Some(map), Some(browser::SampleDrop::Library { lane, root, path })) => dawsu_application::library::Location::new(root.clone(), std::path::PathBuf::from(path)).sample(Some(&root)).and_then(|s| dawsu_application::presentation::assign_sample(&mut *app, &map, &lane, s, false)),
                        _ => Ok(()),
                    };
                    if let Err(error) = set {
                        app.set_error(Some(error));
                    }
                }
            } }
        });
        }

        drums::windows(&ctx, &mut *app, &mut self.drums, self.drum_view.as_ref(), self.scene.as_ref(), &mut self.drum_ui);
        export::window(&ctx, &mut *app, &mut self.export);
        drum_detect::window(&ctx, &mut *app, &mut self.drum_window);
        stems::window(&ctx, &mut *app, &mut self.stem_window);
        graph_window::window(&ctx, &mut *app, &mut self.graph);
        if std::mem::take(&mut self.drum_ui.bounce) {
            self.kit_bounce.show();
        }
        if std::mem::take(&mut self.drum_ui.advanced) {
            self.drum_vst.show();
        }
        drum_vst::window(&ctx, &mut *app, &mut self.drums, &mut self.drum_vst, &jobs);
        if std::mem::take(&mut self.roll.bounce) {
            self.key_bounce.show();
        }
        bounce::kit_window(&ctx, &mut *app, &mut self.drums, &mut self.kit_bounce, &jobs);
        prefs::window(&ctx, &mut *app, &mut self.prefs);
        self.add_lane.show(&ctx, &mut *app);
        self.time_sig.show(&ctx, &mut *app);
        self.edit_dialog.show(&ctx, &mut *app, self.scene.as_ref());
        // The map preview in its own OS window; closing it brings the preview back to the Inspector.
        if self.preview_window && self.map_preview {
            let builder = egui::ViewportBuilder::default().with_title("Map preview").with_inner_size([560.0, 440.0]);
            let (app, state) = (&*app, &mut self.preview);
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
        revert::window(&ctx, &mut *app, &mut self.revert);
        self.midi_import.show(&ctx, &mut *app, &self.drums);
        let lane_names = shared_base::unique_lane_names(self.scene.iter().flat_map(|s| s.lanes.iter().map(|l| l.name.clone())));
        self.shared_base.show(&ctx, &mut *app, &lane_names);
        let draw = dawsu_editor::tools::ToolKind::Draw.command().id;
        let draw_key = app.shortcuts().into_iter().find(|(id, _, _)| *id == draw).and_then(|s| s.2.first().cloned());
        quick_start::show(&ctx, &*app, self.start.home, draw_key.as_deref(), &mut self.quick);
        bounce::keys_window(&ctx, &mut *app, &mut self.roll, &mut self.key_bounce, &jobs);
        self.prompt_open = prompts::show(&ctx, &mut *app);
        if self.keys_mode {
            roll::chord_window(&ctx, &mut *app, &mut self.roll);
        }
        palette::show(&ctx, &mut *app, &mut self.palette);
        if app.is_playing() || app.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }
}
