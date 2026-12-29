use super::{TimingApp, shell::Pick, theme::*};
use dawsu_timing_session::Edit;
use eframe::egui::{self, Button, Key, RichText, Ui, vec2};

impl TimingApp {
    pub(super) fn header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.set_height(35.);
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
            ui.colored_label(CYAN, "Timing");
            if self.session.song.is_none() {
                return;
            }
            if ui.button("Open").on_hover_text("Open song or map   Ctrl+O").clicked() {
                self.pick(ui.ctx(), Pick::Song);
            }
            let wide = ui.available_width() > 955.;
            let width = (ui.available_width() - if wide { 935. } else { 760. }).max(60.);
            let s = &mut self.session;
            let doc = s.song.as_ref().unwrap();
            let src = &doc.source;
            ui.allocate_ui_with_layout(vec2(width, 35.), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.;
                ui.add(egui::Label::new(RichText::new(&src.title).font(semibold(13.))).truncate()).on_hover_text(src.audio_path.to_string_lossy());
                let detail = if doc.is_demo {
                    "Timing exercise".into()
                } else if src.map_path.is_some() {
                    let noun = if src.difficulties == 1 { "difficulty" } else { "difficulties" };
                    format!("{}  •  {} {noun}", src.artist, src.difficulties)
                } else {
                    format!("{}  •  {}", src.artist, clock(doc.duration_ms))
                };
                ui.add(egui::Label::new(RichText::new(detail).color(DIM).size(12.)).truncate());
            });
            let position = s.player.position_ms();
            let beat = doc.beat_at(position);
            ui.separator();
            if ui.button("Start").on_hover_text("Return to the beginning").clicked() {
                s.seek(0.);
                self.timeline.follow();
            }
            let looping = s.loop_range().is_some();
            if ui.add(toggle("Loop", looping)).on_hover_text("Repeat this bar").clicked() {
                s.loop_bar(!looping);
            }
            if ui.button("Stop").clicked() {
                s.player.play(false);
                s.seek(0.);
                self.timeline.follow();
            }
            let playing = s.player.is_playing();
            if ui
                .add(
                    Button::new(RichText::new(if playing { "Pause" } else { "Play" }).font(semibold(13.)).color(ACCENT_INK))
                        .fill(PLAY)
                        .min_size(vec2(55., BUTTON_H)),
                )
                .on_hover_text("Space")
                .clicked()
            {
                s.toggle_play();
                self.timeline.follow();
            }
            ui.label(RichText::new(clock(position)).monospace().size(19.));
            if let Some(b) = beat {
                ui.separator();
                ui.label(RichText::new(format!("{:.3} BPM", 60000. / b.beat_ms)).monospace().color(CYAN));
                if wide {
                    ui.monospace(format!("{}/4   {}.{}", b.meter, b.bar, b.index + 1));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primary(ui, "Export...").on_hover_text("Preview timing   Ctrl+S").clicked() {
                    self.open_preview();
                }
                if ui.button(RichText::new("Re-time...").color(CYAN)).on_hover_text("Compare timing methods for the selection or whole song").clicked() {
                    self.open_retime();
                }
                if wide && ui.button("Copy red lines").clicked() {
                    self.copy(ui.ctx());
                }
                if add_enabled(ui, self.session.can_redo(), Button::new("Redo")).clicked() {
                    self.session.redo();
                }
                if add_enabled(ui, self.session.can_undo(), Button::new("Undo")).clicked() {
                    self.session.undo();
                }
            });
        });
    }

    pub(super) fn audition(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.;
            if ui.available_width() < 1120. {
                ui.spacing_mut().button_padding.x = 4.;
                ui.spacing_mut().slider_width = 60.;
            }
            ui.colored_label(DIM, "Song");
            let mut changed = ui.add(egui::Slider::new(&mut self.song_gain, 0.0..=1.0).show_value(false)).accessible_name("Song volume").changed();
            if ui.add(toggle("Click", self.click)).on_hover_text("Toggle the metronome").clicked() {
                self.click = !self.click;
                changed = true;
            }
            if ui.add(egui::Slider::new(&mut self.click_gain, 0.0..=1.0).show_value(false)).accessible_name("Click volume").changed() {
                self.click = true;
                changed = true;
            }
            if changed {
                self.gains();
            }
            ui.separator();
            for speed in [0.25, 0.5, 0.75, 1.] {
                if ui.add(Button::new(format!("{}%", (speed * 100.) as u32)).selected(self.speed == speed)).clicked() && self.speed != speed {
                    let old_hint = self.hint.take();
                    if self.session.message == Self::tap_message(old_hint) {
                        self.session.message.clear();
                    }
                    self.speed = speed;
                    self.session.player.set_speed(speed);
                }
            }
            ui.separator();
            self.monitor_controls(ui);
            ui.separator();
            if ui.button("Tap  T").on_hover_text("Tap along to estimate the BPM").clicked() {
                self.tap(ui.ctx());
            }
            if ui.button("Beat 1 is here").on_hover_text("1").clicked() {
                self.downbeat();
            }
            ui.separator();
            if ui.button("-").on_hover_text("Zoom out").clicked() {
                self.timeline.zoom_out();
            }
            if ui.button("+").on_hover_text("Zoom in").clicked() {
                self.timeline.zoom_in();
            }
            if ui.button("Reset zoom").clicked() {
                self.timeline.reset_zoom();
            }
            if ui.button("Follow").clicked() {
                self.timeline.follow();
            }
        });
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
    fn downbeat(&mut self) {
        self.session.edit(Edit::Downbeat { at_ms: self.session.player.position_ms() });
    }

    fn step(&mut self, forward: bool, bar: bool) {
        let Some(doc) = &self.session.song else { return };
        let now = self.session.player.position_ms();
        let beats = &doc.beats;
        let target = if forward {
            let i = beats.partition_point(|b| b.time_ms <= now + 0.01);
            beats[i..].iter().find(|b| !bar || b.index == 0)
        } else {
            let i = beats.partition_point(|b| b.time_ms < now - 0.01);
            beats[..i].iter().rev().find(|b| !bar || b.index == 0)
        };
        let edge = if forward { doc.duration_ms } else { 0. };
        self.session.seek(target.map_or(edge, |b| b.time_ms).clamp(0., doc.duration_ms));
        self.timeline.follow();
    }

    pub(super) fn shortcuts(&mut self, ctx: &egui::Context) {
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
        } else if m.is_none() && self.session.song.is_some() {
            let at_ms = self.session.player.position_ms();
            if hit(Key::Space) {
                self.session.toggle_play();
                self.timeline.follow();
            } else if hit(Key::Num1) {
                self.downbeat();
            } else if hit(Key::T) {
                self.tap(ctx);
            } else if hit(Key::N) {
                self.check(false);
            } else if hit(Key::Enter) {
                self.session.edit(Edit::Confirm { at_ms });
            } else if hit(Key::L) {
                self.session.edit(Edit::Lock { at_ms });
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
