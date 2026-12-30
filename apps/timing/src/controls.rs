use super::{TimingApp, shell::Pick, theme::*};
use dawsu_timing_session::Edit;
use eframe::egui::{self, Button, Key, RichText, Ui, vec2};
mod snap;
mod zoom;

pub(super) const MAP_METER_TIP: &str = "Use the map’s timing and meter. This removes all local signatures and click patterns. Undo restores them. Locked beats stay in place and may add red lines.";

impl TimingApp {
    pub(super) fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.set_height(35.);
            let wide = ui.available_width() >= 1120.;
            ui.spacing_mut().item_spacing.x = if wide { 7. } else { 5. };
            let (mark, _) = ui.allocate_exact_size(vec2(24., 26.), egui::Sense::hover());
            pulse(ui.painter(), mark.center(), 1.);
            ui.visuals_mut().widgets.inactive.weak_bg_fill = TOP;
            ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
            ui.menu_button(RichText::new("dawsu!").font(semibold(18.)), |ui| {
                ui.spacing_mut().item_spacing.y = 3.;
                ui.spacing_mut().interact_size.y = 24.;
                if ui.button("Open song or map     Ctrl+O").clicked() {
                    ui.close();
                    self.pick(ui.ctx(), Pick::Song);
                }
                if ui.button("Open folder").clicked() {
                    ui.close();
                    self.pick(ui.ctx(), Pick::Folder);
                }
                if ui.button("Try example").clicked() {
                    ui.close();
                    self.session.demo();
                    self.sync_song();
                }
                if self.session.drum_status() == dawsu_timing_session::DrumStatus::Ready
                    && ui.button("Unload isolated drums").on_hover_text("Free the drum audio and waveform from memory. Keep the installed model.").clicked()
                {
                    ui.close();
                    self.session.drop_drums();
                }
                ui.separator();
                if ui.button("Keyboard shortcuts").clicked() {
                    ui.close();
                    self.help = true;
                }
            });
            if wide || self.session.song.is_none() {
                ui.colored_label(CYAN, "Timing");
            }
            if self.session.song.is_none() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Keyboard shortcuts").clicked() {
                        self.help = true;
                    }
                });
                return;
            }
            if icon_button(ui, Symbol::Open, "Open", "Open song or map   Ctrl+O", true, false, false, 30., BUTTON_H).clicked() {
                self.pick(ui.ctx(), Pick::Song);
            }
            let width = (ui.available_width() - if wide { 837. } else { 726. }).max(54.);
            let s = &mut self.session;
            let doc = s.song.as_ref().unwrap();
            let src = &doc.source;
            ui.allocate_ui_with_layout(vec2(width, 35.), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.;
                let detail = if doc.is_demo {
                    "Timing exercise".into()
                } else if src.map_path.is_some() {
                    let noun = if src.difficulties == 1 { "difficulty" } else { "difficulties" };
                    let summary = format!("{}  •  {} {noun}", src.artist, src.difficulties);
                    if src.difficulty.is_empty() { summary } else { format!("[{}]  •  {summary}", src.difficulty) }
                } else {
                    format!("{}  •  {}", src.artist, clock(doc.duration_ms))
                };
                let metadata = |ui: &mut Ui| {
                    ui.strong(&src.title);
                    ui.label(&detail);
                    ui.weak(src.audio_path.to_string_lossy());
                };
                for text in [RichText::new(&src.title).font(semibold(13.)), RichText::new(&detail).color(DIM).size(12.)] {
                    ui.add(egui::Label::new(text).truncate().show_tooltip_when_elided(false)).on_hover_ui(metadata);
                }
            });
            let position = s.player.position_ms();
            let beat = doc.beat_at(position);
            let local = doc.count.bar_at(position).zip(doc.count.beat_number(position));
            let active = doc.track.at(position);
            let signature = if let Some((bar, unit)) = local {
                Some(format!("{}/{}  {}.{}", bar.numerator, bar.denominator, bar.number, unit))
            } else if let Some(sig) = active {
                Some(format!("{}/{}", sig.numerator, sig.denominator))
            } else {
                beat.map(|b| format!("{}/4  {}.{}", b.meter, b.bar, b.index + 1))
            };
            let custom = active.is_some();
            ui.separator();
            if Symbol::Start.button(ui, "Start", 31., BUTTON_H, CARD, false).on_hover_text("Return to the beginning").clicked() {
                s.seek(0.);
                self.timeline.follow();
            }
            let looping = s.loop_range().is_some();
            if Symbol::Loop.button(ui, "Loop", 31., BUTTON_H, if looping { SELECTED } else { CARD }, false).on_hover_text("Loop · Repeat this bar").clicked() {
                s.loop_bar(!looping);
            }
            if Symbol::Stop.button(ui, "Stop", 31., BUTTON_H, CARD, false).on_hover_text("Stop").clicked() {
                s.player.play(false);
                s.seek(0.);
                self.timeline.follow();
            }
            let (symbol, label) = if s.player.is_playing() { (Symbol::Pause, "Pause") } else { (Symbol::Play, "Play") };
            if symbol.button(ui, label, 74., BUTTON_H, PLAY, true).on_hover_text("Space").clicked() {
                s.toggle_play();
                self.timeline.follow();
            }
            ui.add_space(4.);
            let well = ui.painter().add(egui::Shape::Noop);
            let time = ui.label(RichText::new(clock(position)).monospace().size(19.)).on_hover_text("Playback position · minutes, seconds and milliseconds");
            if let Some(signature) = signature {
                ui.separator();
                let layout = if wide { egui::Layout::left_to_right(egui::Align::Center) } else { egui::Layout::top_down(egui::Align::Min) };
                let clicked = ui
                    .allocate_ui_with_layout(vec2(if wide { 207. } else { 107. }, 35.), layout, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        if let Some(b) = beat {
                            ui.label(RichText::new(format!("{:.3} BPM", 60000. / b.beat_ms)).monospace().size(13.).color(VIOLET))
                                .on_hover_text("Map tempo in quarter notes per minute");
                        }
                        let tip = if custom { "Local time signature · Bar and beat" } else { "Map time signature · Bar and beat" };
                        let color = if custom { TEAL } else { DIM };
                        ui.allocate_ui_with_layout(vec2(105., 16.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 3.;
                            let prefix = ui
                                .add(egui::Label::new(RichText::new(if custom { "Local" } else { "Map" }).size(11.).color(color)).sense(egui::Sense::click()));
                            let size = (ui.available_width() / (signature.len() as f32 * 0.62)).min(12.);
                            prefix.union(
                                ui.add(egui::Label::new(RichText::new(&signature).monospace().size(size).color(color)).sense(egui::Sense::click()).extend()),
                            )
                        })
                        .inner
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(format!("{tip}\nEdit time signature and accents   M"))
                        .clicked()
                    })
                    .inner;
                if clicked && self.picker.is_none() && self.preview.is_none() {
                    self.open_meter();
                }
            }
            let mut display = egui::Rect::from_center_size(time.rect.center(), vec2(time.rect.width() + 12., 38.));
            display.max.x = ui.min_rect().right() + 3.;
            ui.painter().set(well, egui::Shape::rect_filled(display, RADIUS_SMALL, PANEL));
            ui.painter().rect_stroke(display, RADIUS_SMALL, (1., EDGE), egui::StrokeKind::Inside);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, Symbol::Export, "Export...", "Preview timing   Ctrl+S", true, false, true, 82., BUTTON_H).clicked() {
                    self.open_preview();
                }
                if icon_button(ui, Symbol::ReTime, "Re-time...", "Compare timing methods for the selection or whole song", true, false, true, 88., BUTTON_H)
                    .clicked()
                {
                    self.open_retime();
                }
                if self.preview.is_some() {
                    ui.allocate_space(egui::vec2(30., BUTTON_H));
                } else if icon_button(ui, Symbol::Copy, "Copy red lines", "Copy red lines", true, false, false, 30., BUTTON_H).clicked() {
                    self.copy(ui.ctx());
                }
                if icon_button(ui, Symbol::Redo, "Redo", "Redo   Ctrl+Y / Ctrl+Shift+Z", self.session.can_redo(), false, false, 30., BUTTON_H).clicked() {
                    self.session.redo();
                }
                if icon_button(ui, Symbol::Undo, "Undo", "Undo   Ctrl+Z", self.session.can_undo(), false, false, 30., BUTTON_H).clicked() {
                    self.session.undo();
                }
            });
        });
    }

    pub(super) fn audition(&mut self, ui: &mut Ui) {
        // Establish the row height before the first slider, including the outlined Click toggle.
        ui.spacing_mut().interact_size.y = 26.;
        ui.horizontal(|ui| {
            let compact = ui.available_width() < 1370.;
            let narrow = ui.available_width() < 1240.;
            let tight = ui.available_width() < 1100.;
            if tight {
                ui.style_mut().text_styles.get_mut(&egui::TextStyle::Button).unwrap().size = 12.;
            }
            ui.spacing_mut().item_spacing.x = if narrow {
                2.
            } else if compact {
                3.
            } else {
                5.
            };
            ui.spacing_mut().button_padding.x = if narrow {
                2.
            } else if compact {
                3.
            } else {
                6.
            };
            ui.spacing_mut().slider_width = if tight {
                52.
            } else if compact {
                64.
            } else {
                76.
            };
            let visuals = ui.visuals_mut();
            visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1., MAJOR);
            visuals.widgets.inactive.weak_bg_fill = TOOLBAR;
            visuals.widgets.inactive.bg_stroke = egui::Stroke::NONE;
            visuals.selection.bg_fill = CYAN.gamma_multiply(0.24);
            visuals.selection.stroke = egui::Stroke::new(1., CYAN);
            let handle = visuals.widgets.inactive.bg_fill;
            visuals.widgets.inactive.bg_fill = INK;
            let divider = |ui: &mut Ui| {
                ui.add(egui::Separator::default().spacing(if tight { 9. } else { 15. }).shrink(3.));
            };
            ui.colored_label(DIM, "Song");
            let mut changed =
                ui.add(egui::Slider::new(&mut self.song_gain, 0.0..=1.0).trailing_fill(true).show_value(false)).accessible_name("Song volume").changed();
            divider(ui);
            if icon_button(ui, Symbol::Click, "Click", "Click · Toggle the metronome", true, self.click, true, 63., 26.).clicked() {
                self.click = !self.click;
                changed = true;
            }
            if ui.add(egui::Slider::new(&mut self.click_gain, 0.0..=1.0).trailing_fill(true).show_value(false)).accessible_name("Click volume").changed() {
                self.click = true;
                changed = true;
            }
            ui.visuals_mut().widgets.inactive.bg_fill = handle;
            if self.meter_editor.is_some() {
                ui.allocate_space(vec2(52. + ui.spacing().item_spacing.x, 26.));
            } else {
                let enabled = self.picker.is_none() && self.preview.is_none();
                let preset = self.session.song.as_ref().and_then(|doc| doc.click_setup.preset_kit()).map_or("Custom", |kit| kit.name());
                let tip = format!("Click sounds · {preset}   Shift+M");
                if icon_button(ui, Symbol::Accents, "Time signature and accents", "Time signature and accents   M", enabled, false, false, 26., 26.).clicked() {
                    self.open_meter();
                }
                if icon_button(ui, Symbol::Sounds, "Click sounds", &tip, enabled, false, false, 26., 26.).clicked() {
                    self.open_click_sounds();
                }
            }
            if changed {
                self.gains();
            }
            divider(ui);
            self.monitor_controls(ui);
            divider(ui);
            if icon_button(ui, Symbol::Tap, "Tap  T", "Tap along to estimate the BPM   T", true, false, !tight, if tight { 28. } else { 68. }, 26.).clicked() {
                self.tap(ui.ctx());
            }
            if icon_button(ui, Symbol::Downbeat, "Beat 1 is here", "Set beat 1 here   1", true, false, !narrow, if narrow { 28. } else { 112. }, 26.).clicked()
            {
                self.downbeat();
            }
            divider(ui);
            self.snap_controls(ui);
            divider(ui);
            if icon_button(ui, Symbol::ZoomOut, "-", "Zoom out · Show more time in each row", true, false, false, 28., 26.).clicked() {
                self.timeline.zoom_out();
            }
            if icon_button(ui, Symbol::ZoomIn, "+", "Zoom in · Spread beats across the row", true, false, false, 28., 26.).clicked() {
                self.timeline.zoom_in();
            }
            if icon_button(ui, Symbol::Fit, "Reset zoom", "Reset grid zoom. Beat detail has its own reset.", true, false, false, 28., 26.).clicked() {
                self.timeline.reset_zoom();
            }
            divider(ui);
            if icon_button(ui, Symbol::Follow, "Follow", "Follow the playhead · Resume automatic scrolling", true, false, false, 28., 26.).clicked() {
                self.timeline.follow();
            }
            ui.add_space(5.);
            self.zoom_controls(ui);
        });
    }

    pub(super) fn playback_speed(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.x = 4.;
        ui.spacing_mut().button_padding = vec2(3., 2.);
        ui.separator();
        ui.colored_label(DIM, "Speed");
        for (speed, label) in [(0.25, "25%"), (0.5, "50%"), (0.75, "75%"), (1., "100%")] {
            let selected = self.speed == speed;
            let button: Button<'_> = toggle(label, selected);
            if ui.add_sized([46., 24.], button).on_hover_text(format!("Play at {label} speed")).clicked() && !selected {
                let old_hint = self.hint.take();
                if self.session.message == Self::tap_message(old_hint) {
                    self.session.message.clear();
                }
                self.speed = speed;
                self.session.player.set_speed(speed);
            }
        }
    }

    fn gains(&mut self) {
        self.session.player.set_gains(self.song_gain, if self.click { self.click_gain } else { 0. });
    }
    pub(super) fn check(&mut self, worst: bool) {
        self.click = true;
        if self.click_gain == 0. {
            self.click_gain = 0.65;
        }
        self.gains();
        self.session.next_check(worst);
        self.timeline.follow();
    }
    fn tap(&mut self, ctx: &egui::Context) {
        self.hint = self.session.tap(ctx.input(|i| i.time));
        self.session.message = Self::tap_message(self.hint);
    }
    fn tap_message(hint: Option<f64>) -> String {
        hint.map_or_else(|| "Keep tapping along to the beat.".into(), |bpm| format!("Tapped {bpm:.2} BPM. Choose Use tap to set the tempo."))
    }
    fn edit_time(&self) -> f64 {
        let at_ms = self.session.player.position_ms();
        self.session.song.as_ref().map_or(at_ms, |doc| crate::timeline::edit_time(doc, at_ms))
    }

    fn downbeat(&mut self) {
        let edit = if self.timeline.snap_enabled && self.session.song.as_ref().is_some_and(|doc| !doc.sheet.lines.is_empty()) {
            Edit::GridPoint { at_ms: self.session.player.position_ms(), divisor: self.timeline.divisor(), downbeat: true }
        } else {
            Edit::Downbeat { at_ms: self.edit_time() }
        };
        self.session.edit(edit);
    }

    fn step(&mut self, forward: bool, bar: bool) {
        let Some(doc) = &self.session.song else { return };
        let now = self.session.player.position_ms();
        let edge = if forward { doc.duration_ms } else { 0. };
        if bar && !doc.count.bars.is_empty() {
            let bars = &doc.count.bars;
            let target = if forward {
                bars.get(bars.partition_point(|b| b.start_ms <= now + 0.01))
            } else {
                bars[..bars.partition_point(|b| b.start_ms < now - 0.01)].last()
            };
            self.session.seek(target.map_or(edge, |b| b.start_ms).clamp(0., doc.duration_ms));
            self.timeline.follow();
            return;
        }
        if !bar && self.timeline.snap_enabled {
            let grid = dawsu_timing_session::SnapGrid::new(&doc.sheet.lines, doc.duration_ms, self.timeline.divisor());
            self.session.seek(grid.step(now, forward).map_or(edge, |tick| tick.time_ms));
            self.timeline.follow();
            return;
        }
        let beats = &doc.beats;
        let target = if forward {
            let i = beats.partition_point(|b| b.time_ms <= now + 0.01);
            beats[i..].iter().find(|b| !bar || b.index == 0)
        } else {
            let i = beats.partition_point(|b| b.time_ms < now - 0.01);
            beats[..i].iter().rev().find(|b| !bar || b.index == 0)
        };
        self.session.seek(target.map_or(edge, |b| b.time_ms).clamp(0., doc.duration_ms));
        self.timeline.follow();
    }

    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.session.song.is_some() && self.grid_shortcut(ctx) {
            return;
        }
        let m = ctx.input(|i| i.modifiers);
        let hit = |k| ctx.input_mut(|i| i.consume_key(m, k));
        if m.command || m.ctrl {
            if hit(Key::O) {
                self.pick(ctx, Pick::Song);
            } else if hit(Key::S) {
                self.open_preview();
            } else if hit(Key::Y) || (m.shift && hit(Key::Z)) {
                self.session.redo();
            } else if hit(Key::Z) {
                self.session.undo();
            }
        } else if self.session.song.is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, Key::M)) {
            self.open_click_sounds();
        } else if m.is_none() && self.session.song.is_some() {
            if hit(Key::Space) {
                self.session.toggle_play();
                self.timeline.follow();
            } else if hit(Key::M) {
                self.open_meter();
            } else if hit(Key::Num1) {
                self.downbeat();
            } else if hit(Key::T) {
                self.tap(ctx);
            } else if hit(Key::N) {
                self.check(false);
            } else if hit(Key::Enter) {
                self.session.edit(Edit::Confirm { at_ms: self.edit_time() });
            } else if hit(Key::L) {
                self.session.edit(Edit::Lock { at_ms: self.edit_time() });
            } else if hit(Key::ArrowLeft) {
                self.step(false, false);
            } else if hit(Key::ArrowRight) {
                self.step(true, false);
            } else if hit(Key::ArrowUp) {
                self.step(false, true);
            } else if hit(Key::ArrowDown) {
                self.step(true, true);
            }
        }
    }
}

#[test]
fn review_message_keeps_the_selected_time_after_seeking_away() {
    use dawsu_timing_session::{Check, Session};

    let mut session = Session::silent(std::env::temp_dir().join("timing-review-message"));
    session.demo();
    let doc = session.song.as_mut().unwrap();
    doc.checks = vec![
        Check { time_ms: 500., reason: "Check the count".into(), severity: 1. },
        Check { time_ms: 2910., reason: "Attack 7.6 ms early".into(), severity: 2. },
        Check { time_ms: doc.duration_ms, reason: "Check the count".into(), severity: 1. },
    ];
    let mut app = TimingApp::new(session);
    app.check(true);
    assert_eq!(app.session.player.position_ms(), 2910.);
    assert!(app.session.player.is_playing());
    app.session.seek(12000.);
    assert_eq!(app.session.message, "Review 00:02.910 · Attack 7.6 ms early");
    app.check(false);
    assert_eq!(app.session.message, "Review 00:16.000 · Check the count");
    app.session.song.as_mut().unwrap().checks.clear();
    app.check(false);
    assert_eq!(app.session.message, "No spots left to check.");
}
