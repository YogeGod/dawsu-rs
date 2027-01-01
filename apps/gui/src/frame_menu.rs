//! Draw the header and apply menu requests before choosing the visible screen.

use super::*;
use crate::export::places::Place;

impl Native {
    pub(super) fn frame_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, editor: bool, other_modal: bool) -> bool {
        perf_probe::probe!(menu_bar = "menu_bar");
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
                overview: !editor,
                project: self.app.project_file().is_some(),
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
        let mut start_ask = None;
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
                        if showing_start {
                            let free = ui.available_rect_before_wrap();
                            start_ask = start::top_actions::show(
                                ui,
                                free,
                                self.app.is_busy() || other_modal || self.zoom.as_ref().is_some_and(zoom::Zoom::covers_list),
                                &theme::palette(),
                            );
                        }
                        if !showing_start {
                            let mut flex_w = 0.;
                            if !narrow {
                                ui.add_space(12.0);
                                let (chip_max, search_mode) = top_bar::chip_and_search(ui, bar_rect.center().x, editor);
                                let flex_left = ui.cursor().left();
                                perf_probe::probe!(segment = "map_chip");
                                self.feedback.button(ui, chip_max);
                                let title_width = chip_max - (ui.cursor().left() - flex_left);
                                header::map_chip(ui, &mut self.app, self.scene.as_ref(), title_width.max(0.));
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
        if let Some(ask) = start_ask {
            start::run(&mut self.app, &mut self.start, ask);
            if self.app.is_busy() || self.app.has_pending_open() {
                self.overview.arm_origin();
            }
        }
        if go_home && !other_modal {
            self.lane_menu.open = None;
            self.tool_picker = None;
            self.palette.close();
            self.go_to_songs(ctx);
        }
        if open_palette_from_bar && editor && !other_modal {
            self.lane_menu.open = None;
            self.tool_picker = None;
            self.palette.open();
        }
        if header_right.export {
            self.export.open_at(Place::Difficulties);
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
        self.dispatch_menu(ctx, asked, editor, showing_start);
        let showing_start = self.app.document().is_none() || self.start.home;
        if !showing_start {
            self.start.leave(&mut self.app);
        }
        // The one summary-job request per frame: it runs only while the Overview shows (plan § 8.2 M3).
        let overview_visible = (!showing_start && !self.overview.is_editor() && !self.keys_mode) || self.zoom.as_ref().is_some_and(zoom::Zoom::needs_overview);
        self.app.request_mapset_overview(overview_visible, if overview_visible { self.start.songs_cache() } else { None });
        perf_probe::probe_end!(menu_bar);
        showing_start
    }

    fn dispatch_menu(&mut self, ctx: &egui::Context, asked: Option<menus::Ask>, editor: bool, showing_start: bool) {
        match asked {
            Some(menus::Ask::OpenMap) => self.pick_and_open_map(),
            Some(menus::Ask::SwitchDifficulty(path)) if editor && !showing_start => {
                self.app.switch_difficulty(path, self.view.start_ms, self.view.ms_per_px.recip());
            }
            Some(menus::Ask::SwitchDifficulty(path)) => {
                self.overview.arm_origin();
                self.app.request_open(path);
            }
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
            // View › Map preview: on or off for this window only.
            Some(menus::Ask::Window("mapPreview")) => self.map_preview = !self.map_preview,
            Some(menus::Ask::Window("sampleBrowser")) => self.browser.window_open = !self.browser.window_open,
            Some(menus::Ask::Window("preferences")) => self.prefs.show(),
            Some(menus::Ask::Window("folders")) => self.prefs.show_tab("folders"),
            Some(menus::Ask::Window("viewSettings")) => self.prefs.show_tab("view"),
            Some(menus::Ask::Window("startScreen")) => self.go_to_songs(ctx),
            Some(menus::Ask::Window("export")) => self.open_export(),
            Some(menus::Ask::Window("exportToOsu")) => self.app.open_to_osu(),
            Some(menus::Ask::Window("saveProjectAs")) => self.pick_and_save_project(),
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
                if let Err(error) = folder.resolve(None, None, &dawsu_application::data_folder()).and_then(|path| folder.open(&path)) {
                    toasts::show(toasts::Input { tone: "error", title: "Could not open crash log folder".into(), body: error.clone(), ..Default::default() });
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
                    toasts::show(toasts::Input { tone: "error", title: format!("Could not open {label}"), body: error.clone(), ..Default::default() });
                    self.app.set_error(Some(error));
                }
            }
            Some(menus::Ask::Window("revertOriginal")) => self.revert.ask(&mut self.app),
            Some(menus::Ask::Window("freePlugins")) => menus::free_plugins::open(ctx),
            Some(menus::Ask::Window("importMidi")) => self.midi_import.open(&self.app, &self.drums),
            Some(menus::Ask::Window("sharedBase")) => self.shared_base.show_window(),
            Some(menus::Ask::Window("addLane")) => self.add_lane.open(&mut self.app),
            Some(menus::Ask::Window("usedOnly")) => {
                self.lane_options.toggle_used(self.scene.as_ref());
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
            Some(menus::Ask::Window("fit")) => self.fit_timeline(ctx),
            Some(menus::Ask::Window("deleteActiveLane")) => {
                // At once without hits, else after a question.
                // The scene's lane, so a lane the filter, Used only or a fold hides still goes.
                let active = self.app.active_lane();
                match self.scene.as_ref().and_then(|s| s.lanes.get(active)).map(|l| (l.source_key.clone(), l.name.clone(), l.hit_count, l.can_delete)) {
                    Some((key, name, hits, true)) => self.ask_delete(key, name, hits),
                    Some((key, ..)) => self.remove_lane(&key),
                    None => self.app.set_error(Some("No active lane to delete.".to_string())),
                }
            }
            Some(menus::Ask::Window("openKeysoundProject")) => self.pick_and_open_keysound_project(),
            Some(menus::Ask::Window("saveKeysoundProject")) => self.roll.run(&mut self.app, keysound_files::save()),
            Some(menus::Ask::Window("saveKeysoundsAs")) => keysound_files::save_as(&mut self.app, &mut self.roll),
            Some(menus::Ask::Window("exportMidi")) => {
                let suggested = self
                    .app
                    .document()
                    .and_then(|d| d.path.file_stem())
                    .map(|s| format!("{}.mid", s.to_string_lossy()))
                    .unwrap_or_else(|| "hitsounds.mid".into());
                if let Some(path) = rfd::FileDialog::new().set_title("Export MIDI").set_file_name(&suggested).add_filter("MIDI file", &["mid"]).save_file() {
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
}
