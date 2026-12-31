//! dawsu!'s egui window.
//!
//! `dawsu-native [path/to/map.osu]`

mod add_lane;
mod announce;
mod bookmark_pins;
mod bounce;
mod browser;
mod browser_filters;
mod browser_preview;
mod browser_table;
mod budget_bar;
mod chrome;
mod closing;
mod color_popover;
mod controls;
mod copy_dialog;
mod coverage;
mod crash;
mod cycle_ruler;
pub mod debug_drawer;
mod diagnostics;
mod dock;
mod drum_rebuild_dialog;
mod drum_setup;
mod drum_setup_table;
mod drum_typing_window;
mod drum_velocity_bar;
mod drum_vst;
mod drums;
mod edit_dialogs;
mod editor_screen;
mod event_color;
mod export;
mod feedback;
mod fill_accents;
mod folder_dnd;
mod follow_ui;
mod frame_menu;
mod frame_shortcuts;
mod frame_windows;
mod gpu_memory;
mod grid;
mod header;
mod hit_card;
mod hit_motion;
mod hit_paint;
mod hit_tail;
mod hs_labels;
mod icon_data;
mod init;
mod input;
mod inspector;
mod inspector_chrome;
mod inspector_entry;
mod inspector_playback_summary;
mod inspector_selection;
mod inspector_track_header;
mod keysound_files;
mod keysound_keys;
mod keysounds;
mod lane_actions;
mod lane_menu;
mod lane_select;
mod lanes;
mod list_filter;
mod live_sync_ui;
mod map_scene;
mod menu_requests;
mod menus;
mod menus_data;
mod midi_import;
mod mixer;
#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/mockups/mod.rs"]
mod mockups;
mod mode_tabs;
mod osu_link_ui;
mod overview_screen;
mod palette;
mod panel_sizes;
mod perf_probe;
mod popovers;
mod prefs;
mod preview;
mod problems;
mod project_title;
mod prompts;
mod quasimode;
mod quick_start;
mod repaint;
mod revert;
mod ribbon;
mod roll;
mod roll_tracks;
mod sample_editor;
pub mod schemes;
mod screens;
mod shared_base;
mod skin;
mod slider_lanes;
mod slider_popover;
#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/smoke_tests/mod.rs"]
mod smoke_tests;
mod snap;
mod song_cull;
mod song_objects_ui;
mod sound_sets;
mod spectrum;
mod start;
mod start_drop;
mod status;
mod stems;
mod strip;
pub mod theme;
mod time_sig;
mod timeline;
mod timeline_dnd;
mod timeline_guide;
mod timeline_info_line;
mod timeline_merges;
mod timeline_paint;
mod timeline_ux;
mod to_osu;
mod toasts;
mod toolbar_groups;
mod tools;
mod top_bar;
mod tour_catalog;
mod tour_targets;
mod transport;
mod ux_hints;
mod volume_handles;
mod volume_handles_paint;
mod wave;
mod workspace_preset;
mod workspace_zones;
mod zoom;
mod zoom_sliders;

use dawsu_application::Application;
use dawsu_ui::{colour, fit, volume_bubble};
use dawsu_updater as updater;
use eframe::egui;
use std::path::PathBuf;

#[cfg(test)]
pub(crate) use osu_link_ui::resolve_dropped_path;

pub fn run_app() -> eframe::Result {
    // Test builds: own data folder, emptied once per new build. Before anything reads it.
    #[cfg(feature = "test-helper")]
    debug_drawer::test_helper::profile::start();
    crash::install();
    let mut app = Application::new();
    if let Some(map) = std::env::args_os().nth(1) {
        app.request_open(PathBuf::from(map));
    }
    let mut viewport = egui::ViewportBuilder::default().with_title("dawsu!").with_inner_size([1600.0, 900.0]).with_min_inner_size([640.0, 420.0]);
    if let Some(icon) = chrome::window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, wgpu_options: gpu_memory::wgpu_options(), ..Default::default() };
    let update_state = std::sync::Arc::new(updater::StagedUpdate::default());
    let result = eframe::run_native(
        "dawsu!",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            theme::set_palette(&cc.egui_ctx, schemes::native_palette(&schemes::read()));
            let initial_zoom = prefs::read_scale();
            cc.egui_ctx.set_zoom_factor(initial_zoom);
            // egui quits on Ctrl+Q by default, with no question about unsaved edits.
            cc.egui_ctx.options_mut(|o| o.quit_shortcuts.clear());
            debug_drawer::bind_main_window_hwnd(cc, &mut app);
            let wake_ctx = cc.egui_ctx.clone();
            app.set_live_sync_wake(std::sync::Arc::new(move || wake_ctx.request_repaint()));
            gpu_memory::bind(cc);
            let mut native = Native::new(app, update_state, initial_zoom);
            native.start.enable_project_offers(&native.app);
            Ok(Box::new(native))
        }),
    );
    if let Err(err) = &result {
        gpu_memory::report_start_failure(err);
    }
    result
}

pub struct Native {
    app: Application,
    view: timeline::View,
    /// The lanes and song row of the open map, rebuilt when another map opens.
    lanes: timeline::Lanes,
    song: timeline::Song,
    rows_for: Option<PathBuf>,
    song_generation: u64,
    transport: transport::Transport,
    pub(crate) follow: follow_ui::FollowState,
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
    /// Floating Cubase 8x2 Track/Event color swatch popover.
    color_popover: color_popover::ColorPopoverState,
    /// Floating Song-bar slider body/whistle/tick popover.
    slider_popover: slider_popover::SliderPopoverState,
    /// Floating sample-set folder right-click context menu.
    folder_menu: folder_dnd::FolderMenuState,
    export: export::Export,
    /// Playback › Separate drums (AI)….
    stem_window: stems::StemWindow,
    kit_bounce: bounce::KitBounce,
    key_bounce: bounce::KeyBounce,
    prefs: prefs::Prefs,
    start: start::Start,
    feedback: feedback::Feedback,
    /// The zoom between the song list, the Overview and the editor.
    zoom: Option<zoom::Zoom>,
    quick: quick_start::QuickStart,
    /// The window's close, held for unsaved changes.
    closing: closing::Closing,
    drum_vst: drum_vst::DrumVstWindow,
    /// Revert mapset to original's question.
    revert: revert::Revert,
    /// The overview's sibling-difficulty ribbon (Diffs).
    ribbon: diagnostics::Ribbon,
    /// View › Map preview (on at start, as Tauri's `mapPreview`), and what it shows.
    map_preview: bool,
    /// The preview is in its own window (Tauri `preview_window_open`); the panel says so.
    preview_window: bool,
    preview: preview::Preview,
    /// File › Import MIDI….
    midi_import: midi_import::MidiImport,
    /// Which lanes show (Lane options: Used only, the filter).
    lane_options: popovers::LaneOptions,
    /// Map › Shared Base layer….
    shared_base: shared_base::SharedBase,
    toasts: toasts::Stack,
    /// Edit › Add lane… and the lane column's Add lane row.
    add_lane: add_lane::AddLane,
    lane_menu: lane_menu::LaneMenu,
    /// The confirm for removing the selected lanes (P2-04 S2).
    bulk_delete: Option<lane_select::BulkDelete>,
    copy: copy_dialog::CopyDialog,
    generate: prompts::GenerateDialog,
    /// File › Export .osz… confirmation & post-save export handoff.
    pub(crate) export_osz: prompts::ExportOszDialog,
    /// Transport time signature editor.
    time_sig: time_sig::TimeSignatures,
    /// Quantize…, Repeat…, Edit range… and Scale by volume….
    edit_dialog: edit_dialogs::EditDialog,
    /// The hold-key tool quasimode, and whether a pointer stroke on the timeline is under way.
    quasimode: quasimode::Quasimode,
    keys_quasimode: quasimode::Quasimode<tools::KeysoundTool>,
    stroke: bool,
    /// Musical Typing (Alt+K) in Hitsounds/Drums: A to ; play the visible rows without Tap record armed.
    musical_typing: bool,
    writes: announce::Seen,
    playback_start: dawsu_application::presentation::PlaybackStart,
    /// Sound sets: Place, Save selection, Placement.
    sound_sets: sound_sets::SoundSets,
    /// Shared GitHub Releases updater state (launched on exit when armed).
    update_state: std::sync::Arc<updater::StagedUpdate>,
    /// Per-difficulty matched counts for the Shared Base difficulty strip.
    strip_matched: std::collections::HashMap<PathBuf, usize>,
    /// The leniency `strip_matched` was counted at (the Shared Base window's).
    strip_leniency: f64,
    /// The selection as a modding timestamp (`00:42:123 (1,2) -`), built once per view state.
    selection_stamp: Option<String>,
    /// Last persisted UI zoom factor.
    last_zoom: f32,
    /// Where the Left Inspector and Right Zone were drawn last frame (status bar hover hints + tests).
    zones: workspace_zones::ZoneRects,
    /// Background osu! link worker (`find_open_osu_map` / `reload_osu_editor`).
    osu_link_rx: Option<std::sync::mpsc::Receiver<osu_link_ui::OsuLinkDone>>,
    /// `F12` runtime debug drawer (`DebugOptions` + live theme tokens).
    debug_drawer: debug_drawer::DebugDrawer,
    sample_editor_ui: sample_editor::SampleEditorUiState,
    /// The Overview screen (P3-02b): which screen shows, its selection and a pending open.
    pub(crate) overview: overview_screen::State,
    #[cfg(test)]
    pub(crate) open_map_dialog_requests: usize,
    #[cfg(test)]
    pub(crate) import_osz_dialog_requests: usize,
    #[cfg(test)]
    pub(crate) open_keysound_dialog_requests: usize,
    #[cfg(test)]
    pub(crate) attach_stem_dialog_requests: usize,
}

impl Native {
    pub(crate) fn pick_and_attach_drum_stem(&mut self) {
        #[cfg(test)]
        {
            self.attach_stem_dialog_requests += 1;
        }
        #[cfg(not(test))]
        if let Some(file) = rfd::FileDialog::new().set_title("Attach drum stem").add_filter("Audio", &["wav", "ogg", "mp3", "flac"]).pick_file() {
            self.app.load_drum_stem(file);
        }
    }

    fn pick_and_open_keysound_project(&mut self) {
        #[cfg(test)]
        {
            self.open_keysound_dialog_requests += 1;
        }
        #[cfg(not(test))]
        if let Some(ask) = keysound_files::ask_open() {
            self.keys_mode = true;
            self.roll.run(&mut self.app, ask);
        }
    }

    /// Fits the whole difficulty across the visible timeline width (Left Inspector and Right Zone).
    fn fit_timeline(&mut self, ctx: &egui::Context) {
        let total = self.view.sizes.client_width(ctx);
        let prefs = self.app.preferences();
        let width = f64::from(self.view.sizes.workspace(total, prefs.show_inspector, prefs.show_browser).grid);
        self.view.start_ms = 0.0;
        self.view.ms_per_px = self.app.duration_ms().max(1000.0) / width;
    }
}

fn mix(app: &mut Application, keys: &[String], operation: &str) {
    let lanes: Vec<_> = keys.iter().filter_map(|k| dawsu_application::presentation::lane_by_key(app, k).ok()).collect();
    let clicked = lanes.first().cloned();
    dawsu_application::presentation::mix_lanes(app, lanes, operation, clicked);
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
    pub fn draw_ui(&mut self, ui: &mut egui::Ui) {
        let prev_mode = self.mode_tuple();
        let ctx = ui.ctx().clone();
        {
            perf_probe::probe!("app.poll");
            announce::poll(&mut self.app, &mut self.start, &mut self.toasts);
        }
        perf_probe::probe!(other_jobs = "other_jobs");
        tour_targets::begin_frame(&ctx);
        self.prefs.poll_updates(&ctx);
        let linking = self.osu_link_rx.is_some();
        self.poll_osu_link(&ctx);
        if linking && self.osu_link_rx.is_none() {
            self.overview.arm_origin();
        }
        self.roll.poll_background(&ctx, &mut self.app);
        let closing = self.feedback.before_close(&ctx, &self.app, &mut self.closing)
            || closing::guard(&ctx, &mut self.app, &mut self.closing, &self.update_state, &mut self.prefs.update_armed);
        project_title::update(&ctx, &self.app);
        let path = self.app.document().map(|d| d.path.clone());
        perf_probe::probe_end!(other_jobs);
        let (scene_token, scene_changed) = self.sync_frame_scene();
        perf_probe::probe!(view_sync = "view_sync");
        hit_motion::update(&mut self.view, scene_changed.then_some(&self.lanes), &self.app, &ctx);
        // The difficulty tabs count matches at the Shared Base window's leniency, so both agree.
        let leniency = self.shared_base.leniency();
        if scene_changed || self.strip_leniency != leniency {
            self.strip_leniency = leniency;
            self.strip_matched =
                if self.app.shared_base_enabled() { strip::matched_counts(&self.app.shared_base_diff_projections(leniency)) } else { Default::default() };
        }
        // Persist interface scale whenever changed via Preferences or Ctrl+=/Ctrl+-/Ctrl+0.
        let zoom_now = ctx.zoom_factor();
        if (zoom_now - self.last_zoom).abs() > 0.005 {
            self.last_zoom = zoom_now;
            prefs::write_scale(zoom_now);
        }
        // Handle .osu, .osz, or mapset folders dropped onto the native window (OS audio drops run below once modal state is known).
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        let mut pending_audio_drop = Vec::new();
        if let Some(file) = osu_link_ui::resolve_dropped_path(&dropped) {
            if !self.app.is_busy() {
                self.app.request_open(file);
                self.overview.arm_origin();
                self.start.home = false;
            }
        } else if !dropped.is_empty() && !self.start.home && !self.keys_mode && !self.app.is_busy() && self.overview.is_editor() {
            pending_audio_drop = timeline_dnd::audio_files_in(&dropped);
        }
        self.token = Some(scene_token);
        self.writes.frame(announce::View::from_app(&self.app));
        // Live Sync can replace objects without changing the map path or waveform.
        // Keep the viewport and selection intact on a same-path refresh.
        let generation = self.app.document_generation();
        if path != self.rows_for || self.song_generation != generation || self.song.peaks.len() != self.app.active_waveform().len() {
            self.song = timeline::song(&self.app);
            self.song_generation = generation;
            self.inspector.objects = self.song.points.iter().map(|p| p.1).collect();
        }
        if path != self.rows_for {
            self.rows_for = path.clone();
            self.view = timeline::View {
                start_ms: self.scene.as_ref().map_or(0.0, |scene| scene.view_start),
                ms_per_px: self.app.zoom().recip(),
                song_height: timeline_ux::clamp_song_height(self.app.preferences().song_bar_height),
                sizes: self.view.sizes,
                ..timeline::View::default()
            };
            self.follow.reset_for_map(self.app.playhead_seek_revision());
            let _ = self.transport.take_jumped_ms();
            self.roll.clear_selection();
            self.roll.cancel_active_stroke();
            self.roll.piano_mouse_pitch = None;
            self.color_popover.close();
            self.drum_ui.clear_for_map_change(&mut self.app);
            // A new difficulty starts with every lane and no filter, as Tauri's does (Used only is a
            // snapshot of the last one's lanes); the rows are built again on the next frame.
            if self.lane_options != popovers::LaneOptions::default() {
                self.lane_options = popovers::LaneOptions::default();
                self.token = None;
            }
            ctx.request_repaint();
        }
        self.overview_frame(self.app.document().is_none() || self.start.home);
        if let Some(path) = self.overview.opened.take() {
            self.zoom_into_editor(&ctx, &path);
        }
        self.zoom_frame(&ctx);
        let editor = self.overview.is_editor();
        // Opens the drum instrument picker once for a `vst3_kit` starter map with no VST3 loaded.
        if let Some(scene) = self.scene.as_ref()
            && scene.starter_mode == Some("vst3_kit")
            && self.app.drum_vst().is_none()
            && self.auto_opened_drum_picker_for.as_ref() != Some(&scene.path)
        {
            self.auto_opened_drum_picker_for = Some(scene.path.clone());
            self.drum_ui.force_open_picker = true;
        }
        self.inspector.mode = inspector::InspectorMode::from_flags(self.keys_mode, self.drum_view.as_ref().is_some_and(|v| v.enabled));
        self.browser.editor_mode = self.inspector.mode;
        // Hitsounds/Drums Musical Typing ends when Keysounds mode starts (it has its own).
        self.musical_typing &= !self.keys_mode;
        let (blocking_dialog, other_modal) = self.frame_modals(&ctx, closing);
        // A popup or the field losing focus owns Escape before the overlay and editor shortcuts.
        let text_focus = egui::Id::unique("editor-text-focus");
        let widget_escape = ctx.input(|i| i.key_pressed(egui::Key::Escape))
            && (egui::Popup::is_any_open(&ctx) || ctx.data(|d| d.get_temp::<bool>(text_focus).unwrap_or_default()));
        self.view.sizes.prepare(
            ui,
            &self.app,
            editor && !self.start.home,
            other_modal || self.palette.is_open() || self.tool_picker.is_some() || widget_escape,
        );
        if !pending_audio_drop.is_empty() && !other_modal && !self.palette.is_open() && !self.app.is_stroke_open() {
            let drop_pos = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.interact_pos()));
            if drop_pos.is_none_or(|p| ctx.layer_id_at(p).is_none_or(|l| l.order == egui::Order::Background)) {
                let drums_mode = self.drum_view.as_ref().is_some_and(|v| v.enabled);
                timeline_dnd::apply_os_audio_drop(&mut self.app, &mut self.drums, &self.view.drop_geom, &self.lanes, drums_mode, &pending_audio_drop, drop_pos);
            }
        }
        // Keys run the editor's keymap (the Tauri app's shortcuts: tools 1-4, Delete, Ctrl+Z, Space...),
        // except while the time readout holds typed text or a modal dialog is open.
        if !other_modal && editor && !self.start.home && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::K)) {
            self.lane_menu.open = None;
            self.tool_picker = None;
            self.palette.open();
        }
        // Keysounds mode reads its summary on entry, for another map and after a change from elsewhere.
        if self.keys_mode && (self.roll_for != path || self.roll.is_stale(&self.app)) {
            self.roll_for = path.clone();
            if path.is_some() {
                self.roll.read_again(&mut self.app);
            }
        }
        // F2 goes between the screens (never in Keysounds mode or on Start).
        if self.app.document().is_some()
            && !self.start.home
            && !self.keys_mode
            && !other_modal
            && !self.palette.is_open()
            && !ctx.egui_wants_keyboard_input()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, overview_screen::SHORTCUT))
        {
            self.overview.screen = if editor { overview_screen::Screen::Overview } else { overview_screen::Screen::Editor };
        }
        perf_probe::probe_end!(view_sync);
        let overview_ask = self.frame_shortcuts(&ctx, &path, editor, other_modal, widget_escape);
        let showing_start = self.frame_menu(ui, &ctx, editor, other_modal);
        if self.drum_ui.pack.is_none() {
            self.app.close_kit_sound_editor();
        }
        timeline_paint::drum_guides::sync(ui.ctx(), &mut self.app);
        self.sample_editor_ui.keysounds = self.keys_mode;
        self.sample_editor_ui.drum_name = sample_editor::drum_name(&self.app, self.scene.as_ref());
        sample_editor::show(ui, &mut self.app, &mut self.sample_editor_ui);
        let picker_opened_by_editor = self.show_screen(ui, showing_start, overview_ask, &path, other_modal);
        self.frame_windows(&ctx, text_focus, &path, other_modal, blocking_dialog);
        self.frame_overlays(&ctx, showing_start, other_modal, blocking_dialog, picker_opened_by_editor);
        perf_probe::probe!("finish");
        self.finish_frame(&ctx, prev_mode);
    }

    fn sync_frame_scene(&mut self) -> (dawsu_application::ViewStateToken, bool) {
        // Edits, undo and mutes change the view state: the lanes are read again when it does.
        // The scene (lanes, selection, snap, coverage) is built once per view state and shared.
        // A new map or an edit can change the drum rows (Tauri `sync_on_document_open` each tick).
        {
            perf_probe::probe!("drums.sync");
            self.drums.sync_on_document_open(&mut self.app);
        }
        let tail_row = hit_tail::take_cut_row(&mut self.app);
        let scene_token = self.app.view_state_token().without_transport();
        let scene_changed = self.token != Some(scene_token) || self.drum_rev != self.drums.revision();
        if scene_changed {
            perf_probe::probe!("scene.rebuild");
            self.drum_rev = self.drums.revision();
            self.scene = dawsu_application::view::snapshot_native_scene(&self.app);
            self.selection_stamp = dawsu_application::presentation::selection_timestamp(&self.app);
            self.transport.selection_summary = self.scene.as_ref().and_then(|s| s.selection.as_ref()).map(|s| (s.count, s.start));
            let keys: Vec<(String, String)> =
                self.scene.as_ref().map(|s| s.lanes.iter().map(|l| (l.key.clone(), l.source_key.clone())).collect()).unwrap_or_default();
            let decorated = self.scene.as_ref().and_then(|s| self.drums.build_decorated_view(&self.app, Some((s.lane_order.as_slice(), keys.as_slice()))));
            self.drum_view = decorated.as_ref().map(|d| d.drum_view.clone());
            if let (Some(scene), Some(rows)) = (self.scene.as_mut(), decorated.and_then(|d| d.drum_rows)) {
                scene.drum_rows = Some(rows);
            }
            hit_tail::include_cut_lane(tail_row, self.scene.as_ref(), &mut self.lane_options);
            let drum_rows = self.scene.as_ref().and_then(|s| s.drum_rows.as_ref()).filter(|_| self.drum_view.as_ref().is_some_and(|v| v.enabled));
            self.lanes = match (self.scene.as_ref(), drum_rows) {
                (Some(scene), Some(rows)) => timeline::drum_lanes_with(scene, rows, &self.lane_options),
                (Some(scene), None) => timeline::lanes_with(scene, &self.lane_options),
                _ => timeline::Lanes::default(),
            };
            hit_tail::reveal_cut_lane(tail_row, &self.lanes, &mut self.view, self.app.row_height());
            self.app.set_folded_lanes(&self.scene.as_ref().map_or_else(Vec::new, |scene| self.lanes.folded(scene)));
            self.view.clear_cache();
        }
        (scene_token, scene_changed)
    }
}
