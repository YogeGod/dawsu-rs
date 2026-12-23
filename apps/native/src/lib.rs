//! dawsu-native: dawsu! with a native egui UI, built beside the Tauri app until it covers every
//! feature (rust/DECISIONS.md ADR-002, ADR-003; rust/MAP.md). W0-1: open a map, see its hitsound
//! lanes, play it.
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
mod colour;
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
mod fit;
mod folder_dnd;
mod follow_ui;
mod gpu_memory;
mod grid;
mod header;
mod hit_card;
mod hit_motion;
mod hit_paint;
mod hs_labels;
mod icon_data;
mod input;
mod inspector;
mod inspector_chrome;
mod inspector_entry;
mod inspector_playback_summary;
mod inspector_selection;
mod inspector_track_header;
mod keysound_keys;
mod keysounds;
mod lane_menu;
mod lane_select;
mod lanes;
mod list_filter;
mod live_sync_ui;
mod menu_requests;
mod menus;
mod menus_data;
mod midi_import;
mod mixer;
#[cfg(test)]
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
mod shared_base;
mod skin;
mod slider_lanes;
mod slider_popover;
#[cfg(test)]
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
mod toasts;
mod toolbar_groups;
mod tools;
mod top_bar;
mod tour_catalog;
mod tour_targets;
mod transport;
mod ux_hints;
mod volume_bubble;
mod volume_handles;
mod volume_handles_paint;
mod wave;
mod workspace_preset;
mod workspace_zones;
mod zoom_sliders;

use dawsu_application::Application;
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
            // egui quits on Ctrl+Q by default, with no question about unsaved edits; the Tauri app
            // has no quit key.
            cc.egui_ctx.options_mut(|o| o.quit_shortcuts.clear());
            debug_drawer::bind_main_window_hwnd(cc, &mut app);
            let wake_ctx = cc.egui_ctx.clone();
            app.set_live_sync_wake(std::sync::Arc::new(move || wake_ctx.request_repaint()));
            gpu_memory::bind(cc);
            Ok(Box::new(Native::new(app, update_state, initial_zoom)))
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
    /// The Export window.
    export: export::Export,
    /// Playback › Separate drums (AI)….
    stem_window: stems::StemWindow,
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
    /// The lane header's right-click menu and its dialogs (Tauri `openLaneMenu`).
    lane_menu: lane_menu::LaneMenu,
    /// The confirm for removing the selected lanes (P2-04 S2).
    bulk_delete: Option<lane_select::BulkDelete>,
    /// Map › Copy hitsounds… (Tauri `openCopy`).
    copy: copy_dialog::CopyDialog,
    /// Map › Generate hitsound difficulty… (Tauri `openGenerate`).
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
    fn new(#[allow(unused_mut)] mut app: Application, update_state: std::sync::Arc<updater::StagedUpdate>, initial_zoom: f32) -> Self {
        #[allow(unused_mut)]
        let mut prefs = prefs::Prefs::default();
        #[cfg(not(test))]
        {
            if app.preferences().auto_check_updates {
                prefs.start_update_check(&update_state, true);
            }
            // Load the saved Map Preview skin's playback-only hitsounds in production only so
            // headless smoke_tests remain isolated from %LOCALAPPDATA% and osu.Game.Resources.dll.
            app.set_preview_skin_audio(skin::read_pick());
        }
        let song_height = timeline_ux::clamp_song_height(app.preferences().song_bar_height);
        let sizes = panel_sizes::PanelSizes::read(app.data_root());
        Self {
            app,
            view: timeline::View { song_height, sizes, ..timeline::View::default() },
            lanes: timeline::Lanes::default(),
            song: timeline::Song::default(),
            rows_for: None,
            song_generation: 0,
            transport: transport::Transport::default(),
            follow: follow_ui::FollowState::default(),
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
            color_popover: color_popover::ColorPopoverState::default(),
            slider_popover: slider_popover::SliderPopoverState::default(),
            folder_menu: folder_dnd::FolderMenuState::default(),
            export: export::Export::default(),
            stem_window: stems::StemWindow::default(),
            kit_bounce: bounce::KitBounce::default(),
            key_bounce: bounce::KeyBounce::default(),
            prefs,
            start: start::Start::default(),
            // Test builds never auto-open the first-run tour: its "done" marker is in the real
            // %LOCALAPPDATA%, so on a fresh machine (the release CI runner) it covered the editor
            // and swallowed the headless tests' clicks and drags.
            #[cfg(not(test))]
            quick: quick_start::QuickStart::default(),
            #[cfg(test)]
            quick: quick_start::QuickStart::without_auto_open(),
            closing: closing::Closing::default(),
            drum_vst: drum_vst::DrumVstWindow::default(),
            revert: revert::Revert::default(),
            zones: workspace_zones::ZoneRects::default(),
            ribbon: diagnostics::Ribbon::default(),
            map_preview: true,
            preview_window: false,
            preview: preview::Preview::default(),
            midi_import: midi_import::MidiImport::default(),
            lane_options: popovers::LaneOptions::default(),
            shared_base: shared_base::SharedBase::default(),
            toasts: toasts::Stack::default(),
            add_lane: add_lane::AddLane::default(),
            lane_menu: lane_menu::LaneMenu::default(),
            bulk_delete: None,
            copy: copy_dialog::CopyDialog::default(),
            generate: prompts::GenerateDialog::default(),
            export_osz: prompts::ExportOszDialog::default(),
            time_sig: time_sig::TimeSignatures::default(),
            edit_dialog: edit_dialogs::EditDialog::default(),
            quasimode: quasimode::Quasimode::default(),
            keys_quasimode: quasimode::Quasimode::default(),
            stroke: false,
            musical_typing: false,
            writes: announce::Seen::default(),
            playback_start: dawsu_application::presentation::PlaybackStart::default(),
            sound_sets: sound_sets::SoundSets::default(),
            update_state,
            strip_matched: std::collections::HashMap::new(),
            strip_leniency: shared_base::DEFAULT_LENIENCY_MS,
            selection_stamp: None,
            last_zoom: initial_zoom,
            osu_link_rx: None,
            debug_drawer: debug_drawer::DebugDrawer::default(),
            sample_editor_ui: sample_editor::SampleEditorUiState::default(),
            overview: overview_screen::State::default(),
            #[cfg(test)]
            open_map_dialog_requests: 0,
            #[cfg(test)]
            import_osz_dialog_requests: 0,
            #[cfg(test)]
            open_keysound_dialog_requests: 0,
            #[cfg(test)]
            attach_stem_dialog_requests: 0,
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
            self.overview.arm_origin();
            self.start.home = false;
        }
    }

    fn pick_and_import_osz(&mut self) {
        #[cfg(test)]
        {
            self.import_osz_dialog_requests += 1;
        }
        #[cfg(not(test))]
        if let Some(paths) = rfd::FileDialog::new().set_title("Import .osz archives").add_filter("osu! beatmap archive", &["osz"]).pick_files()
            && !paths.is_empty()
        {
            self.app.request_open_many(paths);
            self.overview.arm_origin();
            self.start.home = false;
        }
    }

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
        if let Some(path) = rfd::FileDialog::new().set_title("Open Keysound project").add_filter("dawsu! Keysound project", &["dawsuks"]).pick_file() {
            self.keys_mode = true;
            self.roll.run(&mut self.app, roll::Ask::Send(serde_json::json!({ "kind": "load_dawsuks", "path": path.to_string_lossy() })));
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
        let result = found
            .ok_or_else(|| "A chosen lane no longer exists. Pick the lanes again.".to_string())
            .and_then(|(map, lane, revision)| self.app.delete_lane(&map, &lane, revision));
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
                if let Some(adjacent) =
                    lane_menu::adjacent_for_move(&self.lanes, row, dir, self.inspector.mode.is_drums()).map(|a| self.lanes.rows[a].colour_key.clone())
                {
                    timeline_dnd::commit_lane_reorder(&mut self.app, self.scene.as_ref(), &lane.colour_key, &adjacent, dir > 0);
                }
                Ok(())
            }
            Item::EditSample => self.app.open_sample_editor_for_lane(lane.scene_row),
            Item::ReplaceSample => {
                // `replace_lane_sample` works on the active lane.
                self.app.set_active_lane(lane.scene_row);
                let identity = self.app.document().and_then(|d| d.composer.lanes.get(lane.scene_row).cloned());
                if let Some(identity) = identity {
                    let files = crate::inspector_track_header::pick_sample_files();
                    if !files.is_empty() {
                        crate::inspector_track_header::apply_picked_sample_files(&mut self.app, &map, Some(&identity), &files);
                    }
                }
                Ok(())
            }
            Item::Colour => {
                self.lane_menu.colour_instrument = self.drums.instrument_color_of_colour_keys(&self.app, self.scene.as_ref(), &lane.own_colour_keys());
                self.lane_menu.colour = Some((map, lane.own_colour_keys(), lane.name.clone()));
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
            Item::OneLane | Item::MainSound | Item::TakeOut => {
                use dawsu_application::drum_view::DrumMapAction;
                let picked = if item == Item::OneLane { lane_select::selected_rows(&self.app) } else { vec![lane.scene_row] };
                let rows = lane_select::drum_rows_of(self.scene.as_ref(), &picked);
                let action = match (item, rows.first()) {
                    (Item::MainSound, Some(&row_index)) => DrumMapAction::MakeMainRow { row_index },
                    (Item::TakeOut, Some(&row_index)) => DrumMapAction::UngroupRow { row_index },
                    _ => DrumMapAction::GroupRows { rows },
                };
                self.drums.apply_action_and_sync(&mut self.app, &map, action)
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
    pub fn draw_ui(&mut self, ui: &mut egui::Ui) {
        let prev_mode = self.mode_tuple();
        let ctx = ui.ctx().clone();
        {
            perf_probe::probe!("app.poll");
            announce::poll(&mut self.app, &mut self.start.home);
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
        let closing = closing::guard(&ctx, &mut self.app, &mut self.closing, &self.update_state, &mut self.prefs.update_armed);
        let path = self.app.document().map(|d| d.path.clone());
        perf_probe::probe_end!(other_jobs);
        // Edits, undo and mutes change the view state: the lanes are read again when it does.
        // The scene (lanes, selection, snap, coverage) is built once per view state and shared.
        // A new map or an edit can change the drum rows (Tauri `sync_on_document_open` each tick).
        {
            perf_probe::probe!("drums.sync");
            self.drums.sync_on_document_open(&mut self.app);
        }
        let scene_token = self.app.view_state_token().without_transport();
        let scene_changed = self.token != Some(scene_token) || self.drum_rev != self.drums.revision();
        if scene_changed {
            perf_probe::probe!("scene.rebuild");
            self.drum_rev = self.drums.revision();
            self.scene = dawsu_application::view::snapshot_native_scene(&self.app);
            self.selection_stamp = dawsu_application::presentation::selection_timestamp(&self.app);
            self.transport.selection_summary = self.scene.as_ref().and_then(|s| s.selection.as_ref()).map(|s| (s.count, s.start));
            // The drum rows decorate the scene as the Tauri `DrumView::decorate` does.
            let keys: Vec<(String, String)> =
                self.scene.as_ref().map(|s| s.lanes.iter().map(|l| (l.key.clone(), l.source_key.clone())).collect()).unwrap_or_default();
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
            self.view.clear_cache();
        }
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
        let editor = self.overview.is_editor();
        // PR #174: auto-open drum instrument picker once when opening a `vst3_kit` starter map with no VST3 loaded.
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
        let other_modal = self.drum_ui.modal()
            || stems::modal(&self.stem_window)
            || bounce::modal(&self.kit_bounce, &self.key_bounce)
            || self.prefs.open
            || self.revert.modal()
            || self.midi_import.is_open()
            || menus::free_plugins::is_open(&ctx)
            || self.add_lane.open
            || self.bulk_delete.is_some()
            || self.lane_menu.modal()
            || self.inspector.modal()
            || self.copy.open
            || self.generate.open
            || self.export_osz.open
            || self.time_sig.open
            || self.edit_dialog.is_open()
            || self.sound_sets.modal()
            || self.export.open
            || self.drum_vst.open
            || self.shared_base.modal()
            || !self.app.sound_set_prompts().is_empty()
            || self.quick.is_open()
            || closing
            || self.prompt_open;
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
        if !other_modal && editor && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::K)) {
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
        let mut overview_ask = None;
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
        perf_probe::probe!(shortcuts = "shortcuts");
        let sample_editor_keys = !other_modal && !self.palette.is_open() && sample_editor::handle_keyboard(&ctx, &mut self.app, &mut self.sample_editor_ui);
        let keys_open = self.app.document().is_some()
            && !widget_escape
            && !sample_editor_keys
            && !transport::typing(&self.transport)
            && !self.palette.is_open()
            && !other_modal
            && !self.start.home
            && editor
            && self.lane_menu.open.is_none()
            && self.tool_picker.is_none()
            && !self.color_popover.is_open()
            && !self.slider_popover.is_open()
            && !self.folder_menu.is_open()
            && !list_filter::is_active(&ctx);
        // Space plays unless a text field has the keyboard (build 3 finding 9). With a button focused,
        // the Space press is taken out before the widgets run, so egui does not turn it into a second
        // click; the button keeps its focus, so the Tab order stays where the user left it.
        // While a stroke is open the press is still taken, but nothing runs (as the keymap path).
        if keys_open && !self.browser.row_focused && !ctx.text_edit_focused() && ctx.memory(|m| m.focused().is_some()) {
            let stroke_open = self.app.is_stroke_open() || self.view.vol_handles.is_active() || (self.keys_mode && self.roll.has_active_stroke());
            let spaces: Vec<egui::Modifiers> = ctx.input_mut(|i| {
                let mut spaces = Vec::new();
                i.events.retain(|e| match e {
                    egui::Event::Key { key: egui::Key::Space, pressed: true, repeat, modifiers, .. } => {
                        if !*repeat {
                            spaces.push(*modifiers);
                        }
                        false
                    }
                    _ => true,
                });
                spaces
            });
            for modifiers in spaces.into_iter().filter(|_| !stroke_open) {
                if self.keys_mode {
                    // Keysounds mode plays on plain Space only (keysound_keys::handle).
                    if !(modifiers.shift || modifiers.ctrl || modifiers.command || modifiers.alt) {
                        self.app.command("play");
                    }
                } else if let Some(chord) = input::chord(egui::Key::Space, modifiers) {
                    self.app.key(chord);
                }
            }
        }
        let keys_free = keys_open && !ctx.egui_wants_keyboard_input();
        // Arrow and page keys over the Mixer step its faders; the timeline does not get them.
        // Keys over a floating window (Export, a menu) belong to it,
        // not the timeline behind it; Space still plays.
        let over_graph = ctx.input(|i| i.pointer.hover_pos()).and_then(|p| ctx.layer_id_at(p)).is_some_and(|layer| {
            layer.order != egui::Order::Background
                && !(self.keys_mode && layer.id == roll::piano_window_id())
                && !(self.musical_typing && !self.keys_mode && layer.id == drum_typing_window::window_id())
        });
        let over_mixer = self.mixer.open && ctx.input(|i| i.pointer.hover_pos()).zip(self.mixer_rect).is_some_and(|(p, r)| r.contains(p));
        // Keep held Keysounds live voices and Tap Recording bars bounded to active Keysounds focus.
        let window_focused = ctx.input(|i| i.focused);
        self.roll.sync_live_taps_guard(&mut self.app, self.keys_mode && !other_modal && !self.start.home && editor, window_focused);
        // A menu, window or the loss of focus ends a held tool key (Tauri `quasimode.cancel`).
        if self.quasimode.is_active() && (!keys_free || !window_focused) {
            self.quasimode.cancel(&mut quasimode::AppHost { app: &mut self.app, dragging: self.stroke }, true);
        }
        if self.keys_quasimode.is_active() && (!keys_free || !self.keys_mode || !window_focused) {
            let roll_dragging = self.roll.has_active_stroke();
            self.keys_quasimode.cancel(&mut quasimode::KeysoundHost { busy: self.app.is_busy(), tool: &mut self.roll.tool, dragging: roll_dragging }, true);
        }
        // Set again by Browser table this frame when a sample row still holds keyboard focus.
        let browser_keys = std::mem::take(&mut self.browser.row_focused);
        if self.keys_mode && (!keys_free || over_graph) {
            // Key-ups always end held typing notes and active tool quasimodes, even when hovering a tooltip/menu or modal opens.
            let now = ctx.input(|i| i.time) * 1000.0;
            let dragging = self.stroke || self.roll.has_active_stroke();
            let mut host = quasimode::KeysoundHost { busy: self.app.is_busy(), tool: &mut self.roll.tool, dragging };
            let digit_ups: Vec<egui::Key> = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key { key: key @ (egui::Key::Num1 | egui::Key::Num2 | egui::Key::Num3 | egui::Key::Num4), pressed: false, .. } => {
                            Some(*key)
                        }
                        _ => None,
                    })
                    .collect()
            });
            for key in digit_ups {
                if let Some(c) = quasimode::key_char(key) {
                    self.keys_quasimode.key_up(&mut host, c, now);
                }
            }
            self.keys_quasimode.tick(&mut host, now);
            keysound_keys::release_key_ups(&ctx, &mut self.app, &mut self.roll);
        } else if keys_free && self.keys_mode && !over_graph {
            // Plain 1-4 in Keysounds map to Cubase Key Editor tools: 1 Select, 2 Scissor, 3 Draw (Pencil), 4 Erase.
            let now = ctx.input(|i| i.time) * 1000.0;
            let tool_keys =
                [('1', tools::KeysoundTool::Select), ('2', tools::KeysoundTool::Split), ('3', tools::KeysoundTool::Draw), ('4', tools::KeysoundTool::Erase)];
            let digits: Vec<(egui::Key, bool, bool, egui::Modifiers)> = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key {
                            key: key @ (egui::Key::Num1 | egui::Key::Num2 | egui::Key::Num3 | egui::Key::Num4),
                            pressed,
                            repeat,
                            modifiers,
                            ..
                        } if !*pressed || !(modifiers.ctrl || modifiers.command || modifiers.shift || modifiers.alt) => {
                            Some((*key, *pressed, *repeat, *modifiers))
                        }
                        _ => None,
                    })
                    .collect()
            });
            let dragging = self.stroke || self.roll.has_active_stroke();
            let mut host = quasimode::KeysoundHost { busy: self.app.is_busy(), tool: &mut self.roll.tool, dragging };
            if dragging {
                self.keys_quasimode.stroke_start(&mut host);
            } else {
                self.keys_quasimode.stroke_end(&mut host);
            }
            for (key, pressed, repeat, m) in digits {
                let Some(c) = quasimode::key_char(key) else { continue };
                if pressed {
                    self.keys_quasimode.key_down_with_dual(&mut host, &tool_keys, None, c, m.ctrl || m.command, m.shift, m.alt, repeat, now);
                } else {
                    self.keys_quasimode.key_up(&mut host, c, now);
                }
            }
            self.keys_quasimode.tick(&mut host, now);
            if self.keys_quasimode.is_active() {
                ctx.request_repaint_after(std::time::Duration::from_millis(30));
            }
            // Copy/Cut of picked notes also puts a short text line on the system clipboard, so the next
            // Ctrl+V in a real window comes back as `Paste` whatever was on the clipboard before.
            let copies = ctx.input(|i| input::copy_or_cut_pressed(&i.events)) && !self.roll.has_active_stroke() && !self.roll.selected_indices().is_empty();
            // Ctrl+V with only a picture on the system clipboard comes as `PasteImage`: it pastes
            // the notes from dawsu!'s own clipboard all the same (no text field has the keyboard here).
            ctx.input_mut(|i| {
                for e in &mut i.events {
                    if matches!(e, egui::Event::PasteImage(_)) {
                        *e = egui::Event::Paste(String::new());
                    }
                }
            });
            if !browser_keys
                && !self.app.is_busy()
                && !self.roll.has_active_stroke()
                && !self.roll.chords_open
                && self.app.tap_recording_armed()
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
                && let Err(error) = status::disarm_recording(&mut self.app)
            {
                self.app.set_error(Some(error));
            }
            // Allow `jumpToTime` (Ctrl+G) and `copyOsuTimestamp` (Ctrl+Shift+C) inside Keysounds too.
            let nav_cmd: Option<&'static str> = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Key { key, pressed: true, modifiers, .. } => {
                        let chord = input::chord(*key, *modifiers)?;
                        self.app.keymap().commands_for(chord.combination()).find_map(|id| match id {
                            "jumpToTime" => Some("jumpToTime"),
                            "copyOsuTimestamp" => Some("copyOsuTimestamp"),
                            _ => None,
                        })
                    }
                    _ => None,
                })
            });
            if let Some(cmd) = nav_cmd {
                self.app.command(cmd);
            } else {
                let snap = self.scene.as_ref().map(keysounds::SnapScene::of).unwrap_or_default();
                keysound_keys::handle(&ctx, &mut self.app, &mut self.roll, &snap, self.scene.as_ref(), browser_keys);
            }
            // `handle` runs Copy/Cut under the same guard (no open stroke), so notes were picked and copied.
            if copies && nav_cmd.is_none() && !self.roll.clipboard.is_empty() {
                ctx.copy_text(input::CLIPBOARD_TEXT.to_owned());
            }
        } else if keys_free {
            // Escape cancels active handle/marquee/tool strokes before reaching `app.key` (C2);
            // mutating shortcuts are suppressed while any stroke is open, while quasimode key-ups
            // still finalize cleanly.
            let stroke_active = self.view.vol_handles.is_active() || self.app.is_stroke_open();
            let taken = self.handle_tool_keys(&ctx, stroke_active, over_graph);
            if stroke_active {
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.view.vol_handles.cancel();
                    self.app.cancel_active_stroke();
                    self.view.pressing = false;
                    self.view.volume_stroke = false;
                    self.stroke = false;
                }
            } else {
                // The Menu key or Shift+F10 opens the active lane's menu at its header (Tauri `openLaneMenu`).
                if !over_graph
                    && !self.app.is_busy()
                    && !self.app.is_stroke_open()
                    && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Menu) || i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10))
                {
                    let active = self.app.active_lane();
                    let at = self.view.header_rects.iter().find(|(row, _)| self.lanes.rows.get(*row).is_some_and(|r| r.members.contains(&active)));
                    if let (Some(&(row, rect)), Some(map)) = (at, path.clone()) {
                        self.lane_menu.open = Some((lane_menu::Target { map, source_key: self.lanes.rows[row].source_key.clone() }, rect.left_bottom()));
                    }
                }
                // Escape disarms & commits tap/MIDI recording before falling through to deselect.
                if !over_graph
                    && !browser_keys
                    && !self.app.is_busy()
                    && !self.app.is_stroke_open()
                    && self.app.tap_recording_armed()
                    && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
                    && let Err(error) = status::disarm_recording(&mut self.app)
                {
                    self.app.set_error(Some(error));
                }
                // When editing inside Slider sounds, Ctrl+A selects only slider sounds (not hitsounds).
                if !over_graph
                    && !browser_keys
                    && !self.app.is_stroke_open()
                    && self.view.slider_lanes.is_editing_sliders(&self.app, &ctx)
                    && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::A))
                {
                    self.view.slider_lanes.select_all(&self.app);
                }
                // Set again by their parts this frame when they still have the keyboard.
                let mark_keys = problems::take_mark_focused();
                let presses = ctx.input(|i| input::collect_editor_chords(&i.events, over_graph, browser_keys, mark_keys, over_mixer, &taken));
                // Tap record: while armed, A to L tap (and record) the visible lanes 1 to 9 instead of their
                // commands (Tauri `tapLaneSlotForKey`, `resolveVisibleTapRow`).
                if !over_graph && ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::K)) {
                    self.musical_typing = !self.musical_typing;
                }
                let armed = self.app.tap_recording_armed() || self.musical_typing;
                let taps: Vec<usize> = ctx.input(|i| {
                    i.events
                        .iter()
                        .filter_map(|e| match e {
                            egui::Event::Key { key, pressed: true, repeat: false, modifiers, .. } if !over_graph => input::tap_slot(*key, *modifiers, armed),
                            _ => None,
                        })
                        .collect()
                });
                let visible: Vec<usize> = self
                    .lanes
                    .header
                    .iter()
                    .filter_map(|h| match h {
                        lanes::HeaderRow::Lane(i) => Some(self.lanes.rows[*i].scene_row),
                        _ => None,
                    })
                    .collect();
                for slot in taps {
                    if let Some(&row) = visible.get(slot) {
                        self.app.tap_lane(row);
                    }
                }
                let presses: Vec<_> = presses.into_iter().filter(|chord| !(armed && input::tap_slot_chord(chord))).collect();
                // N and Shift+N step through the Coverage review's issues (Tauri handles them before the keymap).
                let coverage_step = ctx.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        egui::Event::Key { key: egui::Key::N, pressed: true, modifiers, .. }
                            if !over_graph && !(modifiers.ctrl || modifiers.alt || modifiers.command) =>
                        {
                            Some(!modifiers.shift)
                        }
                        _ => None,
                    })
                });
                if let (Some(forward), Some(scene)) = (coverage_step, self.scene.as_ref()) {
                    if !self.app.preferences().show_set_merges && self.inspector.coverage_filter == coverage::Filter::SetsMerged {
                        self.inspector.coverage_filter = coverage::Filter::All;
                    }
                    coverage::step_playhead(&mut self.app, scene, self.inspector.coverage_filter, forward);
                }
                // Copy/Cut of picked hits also puts a short text line on the system clipboard (see Keysounds above).
                let copies = !self.app.is_busy()
                    && self.scene.as_ref().and_then(|s| s.selection.as_ref()).is_some_and(|s| s.count > 0)
                    && presses.iter().any(|chord| self.app.keymap().commands_for(chord.combination()).any(|id| matches!(id, "copy" | "cut")));
                let timeline_w = (self.view.drop_geom.timeline.right() - self.view.drop_geom.time_left).max(200.0);
                let presses = song_objects_ui::handle_song_object_keys(&mut self.app, &mut self.view, timeline_w, presses);
                for chord in presses.into_iter().filter(|chord| coverage_step.is_none() || chord.key != dawsu_editor::keys::Key::N) {
                    self.app.key(chord);
                }
                if copies {
                    ctx.copy_text(input::CLIPBOARD_TEXT.to_owned());
                }
            }
        } else if self.app.document().is_some()
            && !self.start.home
            && !editor
            && !transport::typing(&self.transport)
            && !self.palette.is_open()
            && !other_modal
            && !list_filter::is_active(&ctx)
            && !ctx.egui_wants_keyboard_input()
        {
            // The Overview's own keys (plan § 8.1 C1): rows, open, play, Save, Open, Help.
            overview_ask = self.overview_keys(&ctx);
        } else if (self.app.document().is_none() || self.start.home) && !self.palette.is_open() && !other_modal && !ctx.egui_wants_keyboard_input() {
            // Only global Start-screen shortcuts run here so pressing Delete/Ctrl+Z/Space on Start
            // never mutates or plays a hidden open beatmap (`start.home == true`).
            let presses: Vec<_> = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Key { key, pressed: true, modifiers, .. } => input::chord(*key, *modifiers),
                        _ => None,
                    })
                    .collect()
            });
            for chord in presses {
                let start_safe =
                    self.app.keymap().commands_for(chord.combination()).any(|id| matches!(id, "open" | "help" | "importOsz" | "openHitsoundFolder"));
                if start_safe {
                    self.app.key(chord);
                }
            }
        }

        // The header row as Tauri's (`header.rs`): mark, menus, map chip, transport, Export…, Save, panels.
        // On the Start screen (no open map or File › Start screen), show only brand + menus pill.
        perf_probe::probe_end!(shortcuts);
        perf_probe::probe!(menu_bar = "menu_bar");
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
                overview: !editor,
            }
        };
        let menu_checks = menus::Checks {
            map_preview: self.map_preview,
            used_only: self.lane_options.used.is_some(),
            show_waveform: self.view.show_waveform,
            sound_first: self.view.sound_first,
            playback_start: self.playback_start,
            rules,
        };
        let selection_time = self.selection_stamp.clone();
        let mut header_right = header::Right::default();
        let mut open_palette_from_bar = false;
        let mut go_home = false;
        let narrow = editor && ui.available_width() < ribbon::STACK_WIDTH;
        let asked = egui::Panel::top("menu")
            .exact_size(52.0)
            .frame(egui::Frame::new().fill(chrome_fill).inner_margin(egui::Margin::symmetric(if narrow { 6 } else { 16 }, 0)))
            .show(ui, |ui| {
                let bar_rect = ui.max_rect();
                let header_level = top_bar::header_fit_level(ui.ctx(), editor, editor && !self.keys_mode, bar_rect.width());
                let asked = ui
                    .horizontal_centered(|ui| {
                        if header::brand(ui, !showing_start, header_level >= 2) {
                            go_home = true;
                        }
                        if !narrow {
                            ui.add_space(12.0);
                            chrome::divider(ui);
                            ui.add_space(12.0);
                        }
                        perf_probe::probe!(segment = "menu_buttons");
                        let asked = top_bar::menus_row(ui, &mut self.app, menu_checks, (!showing_start).then(|| bar_rect.center().x));
                        perf_probe::probe_end!(segment);
                        if !showing_start {
                            let mut flex_w = 0.;
                            if !narrow {
                                ui.add_space(12.0);
                                let (chip_max, search_mode) = top_bar::chip_and_search(ui, bar_rect.center().x, editor);
                                let flex_left = ui.cursor().left();
                                perf_probe::probe!(segment = "map_chip");
                                header::map_chip(ui, &mut self.app, self.scene.as_ref(), chip_max);
                                perf_probe::probe_end!(segment);
                                open_palette_from_bar = top_bar::search_button(ui, search_mode);
                                flex_w = ui.cursor().left() - flex_left;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                perf_probe::probe!(segment = "header_right");
                                header_right = header::right(ui, &mut self.app, editor, editor && !self.keys_mode, header_level, selection_time.as_deref());
                                perf_probe::probe_end!(segment);
                                ui.add_space(8.0);
                                // Transport centred on the window, clipped to the gap between map_chip and Export….
                                let transport_slot = ui.available_rect_before_wrap();
                                if transport_slot.width() > 40.0 {
                                    self.transport.read_only = !editor;
                                    top_bar::centered_in_slot(ui, transport_slot, bar_rect.center().x, |ui| {
                                        perf_probe::probe!(segment = "transport");
                                        transport::show(
                                            ui,
                                            &mut self.app,
                                            &mut self.transport,
                                            selection_time.as_deref(),
                                            self.playback_start,
                                            header_level.saturating_sub(3),
                                        );
                                        perf_probe::probe_end!(segment);
                                    });
                                }
                                // After the transport is drawn, so its width is this pass's at this step.
                                let right_w = (bar_rect.right() - transport_slot.right()).max(0.0);
                                top_bar::record_header_fit(ui.ctx(), header_level, transport_slot.width(), flex_w, bar_rect.width(), right_w);
                            });
                        }
                        asked
                    })
                    .inner;
                if showing_start {
                    let y = bar_rect.bottom() - 0.5;
                    ui.painter().line_segment(
                        [egui::pos2(bar_rect.left() - 16.0, y), egui::pos2(bar_rect.right() + 16.0, y)],
                        egui::Stroke::new(1.0, theme::palette().border),
                    );
                }
                asked
            })
            .inner;
        if go_home && !other_modal {
            self.lane_menu.open = None;
            self.tool_picker = None;
            self.palette.close();
            self.start.home = true;
        }
        if open_palette_from_bar && editor && !other_modal {
            self.lane_menu.open = None;
            self.tool_picker = None;
            self.palette.open();
        }
        if header_right.export {
            self.export.open = true;
        }
        if (header_right.overview || matches!(asked, Some(menus::Ask::Window("mapsetOverview")))) && !self.keys_mode {
            self.overview.screen = overview_screen::Screen::Overview;
        }
        // Defence in depth for the menu rows the Overview turns off (plan P3-02b § 8.1 C1).
        let asked = asked.filter(|a| {
            editor
                || match a {
                    menus::Ask::Window(id) => menus::overview_allows(id),
                    menus::Ask::KeysHistory(_) => false,
                    _ => true,
                }
        });
        {
            match asked {
                Some(menus::Ask::OpenMap) => self.pick_and_open_map(),
                Some(menus::Ask::Window("importOsz")) => self.pick_and_import_osz(),
                Some(menus::Ask::Window("exportOsz")) => self.export_osz.open(&mut self.app),
                Some(menus::Ask::Window("shortcuts")) => self.prefs.show_tab("shortcuts"),
                Some(menus::Ask::Palette) if editor => self.palette.open(),
                Some(menus::Ask::Palette) => {}
                Some(menus::Ask::PlaybackStart(mode)) => self.playback_start = mode,
                Some(menus::Ask::KeysHistory(undo)) => {
                    self.roll.send(&mut self.app, serde_json::json!({ "kind": if undo { "undo" } else { "redo" } }));
                }
                Some(menus::Ask::Window("separateDrumsAi")) => self.stem_window.show(),
                // View › Map preview: on or off for this window only, as Tauri keeps it.
                Some(menus::Ask::Window("mapPreview")) => self.map_preview = !self.map_preview,
                Some(menus::Ask::Window("sampleBrowser")) => self.browser.window_open = !self.browser.window_open,
                Some(menus::Ask::Window("preferences")) => self.prefs.show(),
                Some(menus::Ask::Window("folders")) => self.prefs.show_tab("folders"),
                Some(menus::Ask::Window("viewSettings")) => self.prefs.show_tab("view"),
                Some(menus::Ask::Window("startScreen")) => self.start.home = true,
                Some(menus::Ask::Window("export")) => self.export.open = true,
                Some(menus::Ask::Window("quickStart")) => self.quick.open(),
                Some(menus::Ask::Window("extendedTour")) => self.quick.open_extended(),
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
                        toasts::show(toasts::Input {
                            tone: "error",
                            title: "Could not open crash log folder".into(),
                            body: error.clone(),
                            ..Default::default()
                        });
                        self.app.set_error(Some(format!("Could not open crash log folder: {error}")));
                    }
                }
                Some(menus::Ask::Window(id @ ("helpWiki" | "helpFaq" | "helpBugReport"))) => {
                    use dawsu_application::folders::HelpLink;
                    let (link, label) = match id {
                        "helpWiki" => (HelpLink::Wiki, "Wiki"),
                        "helpFaq" => (HelpLink::Faq, "FAQ"),
                        _ => (HelpLink::BugReport, "Bug Report"),
                    };
                    if let Err(error) = dawsu_application::folders::open_external_url(link.url()) {
                        // Tauri `openHelpLink`: the status says it and a toast too.
                        toasts::show(toasts::Input { tone: "error", title: format!("Could not open {label}"), body: error.clone(), ..Default::default() });
                        self.app.set_error(Some(error));
                    }
                }
                Some(menus::Ask::Window("revertOriginal")) => self.revert.ask(&mut self.app),
                Some(menus::Ask::Window("freePlugins")) => menus::free_plugins::open(&ctx),
                Some(menus::Ask::Window("importMidi")) => self.midi_import.open(&self.app, &self.drums),
                Some(menus::Ask::Window("sharedBase")) => self.shared_base.show_window(),
                Some(menus::Ask::Window("addLane")) => self.add_lane.open(&mut self.app),
                Some(menus::Ask::Window("usedOnly")) => {
                    self.lane_options.used = if self.lane_options.used.is_some() { None } else { self.scene.as_ref().map(popovers::used_keys) };
                    self.token = None;
                }
                Some(menus::Ask::Window("collapseLayers")) => popovers::collapse_layers(&mut self.app, &self.lanes),
                Some(menus::Ask::Window("undoRevert")) => {
                    self.revert.ask_undo(&mut self.app);
                }
                Some(menus::Ask::Window("attachDrumStem")) => self.pick_and_attach_drum_stem(),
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
                    let suggested = self
                        .app
                        .document()
                        .and_then(|d| d.path.file_stem())
                        .map(|s| format!("{}.mid", s.to_string_lossy()))
                        .unwrap_or_else(|| "hitsounds.mid".into());
                    if let Some(path) = rfd::FileDialog::new().set_title("Export MIDI").set_file_name(&suggested).add_filter("MIDI file", &["mid"]).save_file()
                    {
                        match self.app.export_midi(&path) {
                            Ok(count) => toasts::show(toasts::Input {
                                tone: "success",
                                title: "MIDI exported".into(),
                                body: format!("{count} notes written to {}.", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()),
                                ..Default::default()
                            }),
                            Err(error) => toasts::show(toasts::Input { tone: "error", title: "Export MIDI failed".into(), body: error, ..Default::default() }),
                        }
                    }
                }
                Some(menus::Ask::Window("importManiaHitsounds")) => {
                    if let Some(paths) = rfd::FileDialog::new().set_title("Import mania hitsounds").add_filter("osu! difficulty", &["osu"]).pick_files()
                        && !paths.is_empty()
                    {
                        let mut total_hits = 0usize;
                        let mut total_lanes = 0usize;
                        let mut last_err: Option<String> = None;
                        for path in paths {
                            match self.app.import_mania_hitsound_diff(&path) {
                                Ok(report) => {
                                    total_hits += report.hits_imported;
                                    total_lanes += report.lanes_touched;
                                }
                                Err(error) => last_err = Some(error),
                            }
                        }
                        if total_hits > 0 || last_err.is_none() {
                            toasts::show(toasts::Input {
                                tone: "success",
                                title: "Mania hitsounds imported".into(),
                                body: format!("Imported {total_hits} hits across {total_lanes} lanes. Press Ctrl+Z to undo."),
                                ..Default::default()
                            });
                        }
                        if let Some(error) = last_err {
                            toasts::show(toasts::Input { tone: "error", title: "Import mania hitsounds failed".into(), body: error, ..Default::default() });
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
        // The one summary-job request per frame: it runs only while the Overview shows (plan § 8.2 M3).
        let overview_visible = !showing_start && !self.overview.is_editor() && !self.keys_mode;
        self.app.request_mapset_overview(overview_visible, if overview_visible { self.start.songs_cache() } else { None });
        perf_probe::probe_end!(menu_bar);
        if self.drum_ui.pack.is_none() {
            self.app.close_kit_sound_editor();
        }
        timeline_paint::drum_guides::sync(ui.ctx(), &mut self.app);
        self.sample_editor_ui.drum_name = sample_editor::drum_name(&self.app, self.scene.as_ref());
        sample_editor::show(ui, &mut self.app, &mut self.sample_editor_ui);
        let mut picker_opened_by_editor = false;
        if showing_start {
            let _ = self.transport.take_jumped_ms();
            self.mixer_rect = None;
            self.zones = workspace_zones::ZoneRects::default();
            self.view.mixer = false;
            let opening = self.app.is_busy() || self.app.has_pending_open();
            egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::palette().canvas)).show(ui, |ui| {
                self.revert.start_button(ui, &mut self.app);
                if let Some(start::Ask::Preferences(tab)) = start::show(ui, &mut self.app, &mut self.start) {
                    self.prefs.show_tab(tab);
                }
            });
            if !opening && (self.app.is_busy() || self.app.has_pending_open()) {
                self.overview.arm_origin();
            }
        } else if !self.overview.is_editor() {
            // The Overview screen in place of the editor body (plan § 8.2 M3, M5).
            self.mixer_rect = None;
            self.zones = workspace_zones::ZoneRects::default();
            self.show_overview(ui, overview_ask);
        } else {
            let picker_before = self.tool_picker.is_some();
            perf_probe::probe!("show_editor");
            self.show_editor(ui, &ctx, &path, other_modal);
            picker_opened_by_editor = !picker_before && self.tool_picker.is_some();
        }
        perf_probe::probe!(windows = "windows");
        let editing_text = ctx.text_edit_focused();
        ctx.data_mut(|d| d.insert_temp(text_focus, editing_text));

        if self.keys_mode || other_modal || self.palette.is_open() || !self.overview.is_editor() {
            self.lane_menu.open = None;
        }
        let rules = lane_menu::Ctx {
            busy: self.app.is_busy() || self.app.is_stroke_open(),
            drum_view: self.inspector.mode.is_drums(),
            selection: self.scene.as_ref().and_then(|s| s.selection.as_ref()).map_or(0, |s| s.count),
            lane_count: self.scene.as_ref().map_or(0, |s| s.lanes.len()),
            picked_drums: lane_select::drum_rows_of(self.scene.as_ref(), &lane_select::selected_rows(&self.app)).len(),
        };
        if self.bulk_delete.as_ref().is_some_and(|d| d.show(&ctx, &mut self.app)) {
            self.bulk_delete = None;
        }
        if let Some((item, row)) = self.lane_menu.show(&ctx, &self.lanes, &rules, path.as_deref()) {
            self.lane_item(item, row);
        }
        let (renamed, deleted) = self.lane_menu.dialogs(&ctx, &mut self.app);
        self.lane_menu.apply_colour(&mut self.app, &mut self.drums, self.scene.as_ref());
        if let Some((_, colour_key, name)) = renamed.filter(|(t, ..)| path.as_ref() == Some(&t.map)) {
            self.edit_layout(|layout| match name {
                Some(name) => _ = layout.lane_names.insert(colour_key, name),
                None => _ = layout.lane_names.remove(&colour_key),
            });
        }
        if let Some(target) = deleted.filter(|t| path.as_ref() == Some(&t.map)) {
            self.remove_lane(&target.source_key);
        }
        perf_probe::probe_end!(windows);
        perf_probe::probe!(drum_windows = "drum_windows");
        drums::windows(&ctx, &mut self.app, &mut self.drums, self.drum_view.as_ref(), self.scene.as_ref(), &mut self.drum_ui);
        export::window(&ctx, &mut self.app, &mut self.export, &self.lanes);
        stems::window(&ctx, &mut self.app, &mut self.stem_window);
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
        // Dialogs that change the map stay closed on the Overview (§ 8.1 C1); they come back in the editor.
        let editing = self.overview.is_editor();
        if editing {
            self.add_lane.show(&ctx, &mut self.app);
            self.time_sig.show(&ctx, &mut self.app);
        }
        if self.app.take_shortcut_open_request() {
            self.pick_and_open_map();
        }
        if self.app.take_shortcut_help() {
            self.prefs.show_tab("shortcuts");
        }
        self.run_requested_command(&ctx, editing);
        if editing {
            self.inspector.dialogs(&ctx, &mut self.app);
            self.edit_dialog.show(&ctx, &mut self.app, self.scene.as_ref());
            self.copy.show(&ctx, &mut self.app);
            self.generate.show(&ctx, &mut self.app);
            sound_sets::show(&ctx, &mut self.app, &mut self.sound_sets);
        }
        // The map preview in its own OS window; closing it brings the preview back to the Inspector.
        if self.preview_window && self.map_preview {
            let mut builder = egui::ViewportBuilder::default().with_title("Map preview").with_inner_size([560.0, 440.0]);
            if let Some(icon) = chrome::window_icon() {
                builder = builder.with_icon(icon);
            }
            let (app, state) = (&self.app, &mut self.preview);
            let mut picked_skin = None;
            let closed = ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("map-preview"), builder, |ui, _| {
                egui::Frame::new().fill(theme::palette().panel).inner_margin(8).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    // As wide as the window lets the playfield be while the skin row still fits under it.
                    let fit = ((ui.available_height() - 80.0) / 0.75).max(120.0);
                    picked_skin = preview::show(ui, app, state, fit);
                });
                ui.ctx().input(|i| i.viewport().close_requested())
            });
            if let Some(next_skin) = picked_skin {
                self.app.set_preview_skin_audio(next_skin);
            }
            if closed {
                self.preview_window = false;
            }
        }
        browser::window::show_viewport(&ctx, &mut self.app, self.scene.as_ref(), &mut self.browser);
        if !self.shared_base.modal()
            && let Some(result) = self.app.take_shared_base_apply_all_result()
        {
            toasts::show(shared_base::apply_all_toast(result));
        }
        self.toasts.ui(&ctx);
        revert::window(&ctx, &mut self.app, &mut self.revert);
        self.midi_import.show(&ctx, &mut self.app, &self.drums);
        menus::free_plugins::show(&ctx, &mut self.app);
        let lane_names = shared_base::unique_lane_names(self.scene.iter().flat_map(|s| s.lanes.iter().map(|l| l.name.clone())));
        self.shared_base.show(&ctx, &mut self.app, &lane_names);
        let draw = dawsu_editor::tools::ToolKind::Draw.command().id;
        let draw_key = self.app.keymap().keys_of(&draw).first().map(ToString::to_string);
        if let Some(transition) = quick_start::show(&ctx, &self.app, self.start.home, draw_key.as_deref(), &mut self.quick) {
            self.apply_tour_transition(&ctx, transition);
        }
        perf_probe::probe_end!(drum_windows);
        perf_probe::probe!(overlays = "overlays");
        bounce::keys_window(&ctx, &mut self.app, &mut self.roll, &mut self.key_bounce);
        let app_requested_picker = self.app.take_tool_picker_request();
        if app_requested_picker {
            self.tool_picker = ctx.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos())).or_else(|| Some(ctx.content_rect().center()));
        }
        let just_opened_picker = app_requested_picker || picker_opened_by_editor;
        if let Some(at) = self.tool_picker {
            let mut close = other_modal || showing_start || !self.overview.is_editor() || ctx.input(|i| i.key_pressed(egui::Key::Escape));
            let keys_mode = self.keys_mode;
            let resp = egui::Area::new(egui::Id::unique("tool-picker")).order(egui::Order::Foreground).fixed_pos(at).constrain(true).show(&ctx, |ui| {
                theme::popover().show(ui, |ui| {
                    theme::menu(ui);
                    ui.set_min_width(120.0);
                    if keys_mode {
                        for tool in tools::KeysoundTool::ALL {
                            if ui.selectable_label(self.roll.tool == tool, tool.label()).clicked() {
                                self.roll.tool = tool;
                                close = true;
                            }
                        }
                    } else {
                        let current = self.app.tool();
                        for (tool, label) in tools::pills() {
                            if ui.selectable_label(current == tool, label).clicked() {
                                self.app.set_tool(tool);
                                close = true;
                            }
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
        self.export_osz.show(&ctx, &mut self.app);
        self.prompt_open = prompts::show(&ctx, &mut self.app, &mut self.prompt_cache);
        if self.keys_mode {
            roll::chord_window(&ctx, &mut self.app, &mut self.roll);
            roll::piano_window(&ctx, &mut self.app, &mut self.roll);
        } else if self.musical_typing && !showing_start && self.app.document().is_some() {
            let drums_mode = self.drum_view.as_ref().is_some_and(|v| v.enabled);
            drum_typing_window::show(&ctx, &mut self.app, &self.lanes, drums_mode, &mut self.musical_typing);
        }
        color_popover::show_popover(
            &ctx,
            &mut self.color_popover,
            &mut self.app,
            (&mut self.drums, self.scene.as_ref()),
            &mut self.roll,
            showing_start || other_modal || self.palette.is_open(),
            self.keys_mode,
        );
        slider_popover::show_popover(&ctx, &mut self.app, &mut self.slider_popover, showing_start || other_modal || self.palette.is_open());
        slider_lanes::show_tick_popover(&ctx, &mut self.app, &mut self.view.slider_lanes, showing_start || other_modal || self.palette.is_open());
        folder_dnd::show_folder_menu(
            &ctx,
            &mut self.app,
            &self.lanes,
            &mut self.folder_menu,
            &mut self.color_popover,
            showing_start || other_modal || self.palette.is_open() || self.keys_mode,
        );
        palette::show(&ctx, &mut self.app, &mut self.palette);
        self.debug_drawer.show(&ctx);
        perf_probe::probe_end!(overlays);
        perf_probe::probe!("finish");
        self.finish_frame(&ctx, prev_mode);
    }
}
