use super::{TimingApp, theme::*};
use crate::timeline::{edit_beat, edit_time};
use dawsu_timing_session::{Beat, Count, Edit, Scope, SnapGrid};
use eframe::egui::{self, Button, DragValue, RichText, Ui};

mod readout;

#[cfg(test)]
mod passage_tests;

fn section(ui: &mut Ui, title: &str, controls: impl FnOnce(&mut Ui)) {
    egui::Frame::NONE.fill(CARD).inner_margin(egui::Margin::symmetric(5, 1)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(title).font(semibold(14.)));
            controls(ui);
        });
    });
}

fn width(ui: &Ui, count: usize) -> f32 {
    (ui.available_width() - ui.spacing().item_spacing.x * (count - 1) as f32) / count as f32
}

impl TimingApp {
    pub(super) fn inspector(&mut self, ui: &mut Ui) {
        let cursor_ms = self.session.player.position_ms();
        ui.spacing_mut().item_spacing = egui::vec2(5., 3.);
        ui.spacing_mut().button_padding = egui::vec2(6., 4.);
        self.findings(ui, cursor_ms);
        let doc = self.session.song.as_ref();
        let beat = doc.and_then(|d| edit_beat(d, cursor_ms));
        let at_ms = doc.map_or(cursor_ms, |d| edit_time(d, cursor_ms));
        let (split, tick) = if self.timeline.snap_enabled {
            let divisor = self.timeline.divisor();
            let tick = doc.and_then(|d| SnapGrid::new(&d.sheet.lines, d.duration_ms, divisor).nearest(cursor_ms));
            (Edit::GridPoint { at_ms: cursor_ms, divisor, downbeat: false }, tick)
        } else {
            (Edit::Split { at_ms }, None)
        };
        let target = if self.timeline.snap_enabled { tick.map(|t| t.time_ms) } else { beat.map(|b| b.time_ms) };
        let fraction = tick.filter(|t| t.denominator > 1);
        let split_help = match (target, fraction) {
            (Some(ms), Some(t)) => format!(
                "Split at {ms:.3} ms ({}/{} of a map beat). This can add a red line on the preceding beat and shift beats until the next timing section. Count uses the map beat. Confirm and Lock use a nearby mark or the map beat.",
                t.numerator, t.denominator
            ),
            (Some(ms), None) if self.timeline.snap_enabled => format!("Split at {ms:.3} ms on the selected map beat."),
            (Some(ms), None) => format!("Split at {ms:.3} ms on the nearest map beat. Free positioning moves only the playhead."),
            _ => "Create a beat grid before splitting.".to_owned(),
        };
        let locked = doc.is_some_and(|d| {
            // Lock checks the cursor first, then the beat, just like Sheet::apply.
            let mark_at = |time: f64| {
                let marks = &d.sheet.marks;
                let i = marks.partition_point(|m| m.time_ms < time);
                marks[i.saturating_sub(1)..(i + 1).min(marks.len())]
                    .iter()
                    .min_by(|a, b| (a.time_ms - time).abs().total_cmp(&(b.time_ms - time).abs()))
                    .filter(|m| (m.time_ms - time).abs() <= d.sheet.tolerance_ms)
            };
            mark_at(at_ms).or_else(|| mark_at(beat?.time_ms)).is_some_and(|m| m.locked)
        });
        section(ui, "Map beat", |ui| {
            if let Some(t) = fraction {
                ui.colored_label(tick_color(t.denominator), format!("Split {}/{}", t.numerator, t.denominator)).on_hover_text(split_help.as_str());
            }
            if let Some(beat) = beat {
                readout::bar(ui, beat);
            }
        });
        if let Some(ms) = target {
            ui.horizontal(|ui| {
                let (color, hint) = if fraction.is_some() { (AMBER, "May shift later beats") } else { (DIM, "Split on map beat") };
                ui.label(RichText::new(hint).size(12.).color(color)).on_hover_text(split_help.as_str());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("{ms:.3} ms")).monospace().size(12.)).on_hover_text(split_help.as_str());
                });
            });
        }
        ui.horizontal(|ui| {
            let wide = width(ui, 4) + 18.;
            let narrow = width(ui, 4) - 18.;
            for (glyph, label, edit, help, show_text) in [
                (Symbol::Confirm, "Confirm", Edit::Confirm { at_ms }, "Mark this beat as checked   Enter", true),
                (
                    if locked { Symbol::Lock } else { Symbol::Unlock },
                    "Lock",
                    Edit::Lock { at_ms },
                    if locked { "Unlock this beat   L" } else { "Lock this beat   L" },
                    false,
                ),
                (Symbol::Split, "Split", split, split_help.as_str(), true),
                (Symbol::Delete, "Delete", Edit::Delete { at_ms }, "Remove the selected timing edit", false),
            ] {
                let w = if show_text { wide } else { narrow };
                if icon_button(ui, glyph, label, help, true, matches!(glyph, Symbol::Lock), show_text, w, 26.).clicked() {
                    self.session.edit(edit);
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Move all");
            ui.colored_label(if locked { AMBER } else { DIM }, "incl. locks").on_hover_text("Locked beats move with the whole grid.");
            ui.add_sized([64., 24.], DragValue::new(&mut self.nudge).range(1..=999).suffix(" ms"));
            let w = width(ui, 2);
            for (glyph, label, tip, delta_ms) in [
                (Symbol::Earlier, "Earlier", "Move all beats earlier, including locked beats", -self.nudge),
                (Symbol::Later, "Later", "Move all beats later, including locked beats", self.nudge),
            ] {
                if icon_button(ui, glyph, label, tip, true, false, false, w, 24.).clicked() {
                    self.session.edit(Edit::Shift { delta_ms });
                }
            }
        });
        self.tempo(ui, at_ms, beat);
        self.passage(ui);
        section(ui, "osu! time", |_| {});
        ui.horizontal(|ui| {
            ui.label("Sound minus");
            let mut shift = self.shift_drag.unwrap_or(self.session.shift_ms);
            let r = ui.add(DragValue::new(&mut shift).speed(0.1).suffix(" ms").update_while_editing(false));
            if r.dragged() {
                self.shift_drag = Some(shift);
            } else if r.drag_stopped() || r.changed() {
                self.shift_drag = None;
                if shift != self.session.shift_ms {
                    self.session.set_shift(shift);
                }
            }
        });
        ui.colored_label(DIM, "Only exported timing moves. The click stays on the sound.");
    }

    fn passage(&mut self, ui: &mut Ui) {
        let id = ui.make_persistent_id("revealed_passage");
        let Some((start_ms, end_ms)) = self.timeline.selection else {
            ui.data_mut(|d| d.remove::<(f64, f64)>(id));
            section(ui, "Marked stretch", |_| {});
            ui.colored_label(DIM, "Shift + drag across the song to re-time a passage or fit its beats to the drums.");
            return;
        };

        let top = ui.next_widget_position();
        section(ui, "Marked stretch", |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, Symbol::Clear, "Clear", "Clear the marked stretch", true, false, false, 28., 24.).clicked() {
                    self.timeline.selection = None;
                }
            });
        });
        ui.monospace(format!("{} - {}", clock(start_ms), clock(end_ms)));
        let w = ui.available_width();
        if icon_button(ui, Symbol::ReTime, "Re-time selection", "Compare grids for just this passage before applying one", true, false, true, w, BUTTON_H)
            .clicked()
        {
            self.open_retime();
        }
        ui.colored_label(CYAN, "Re-time can change tempo and count.");
        ui.colored_label(DIM, "Fit keeps the beat count.");
        ui.horizontal(|ui| {
            ui.add(DragValue::new(&mut self.tolerance).range(3.0..=15.0).speed(0.1).suffix(" ms")).on_hover_text("How close the beats should be to the drums");
            let fit_width = ui.available_width();
            if icon_button(ui, Symbol::Fit, "Fit closer to drums", "Adjust beat spacing without changing the count", true, false, true, fit_width, 26.)
                .clicked()
            {
                self.session.edit(Edit::Tighten { start_ms, end_ms, tolerance_ms: self.tolerance });
            }
        });
        let straight = icon_button(ui, Symbol::Downbeat, "Make this one red line", "Use a steady tempo across the marked stretch", true, false, true, w, 26.);
        if straight.clicked() {
            self.session.edit(Edit::Straighten { start_ms, end_ms });
        }

        // The timeline updates after the inspector. Wait for the final drag endpoint.
        if ui.input(|i| i.pointer.primary_released()) {
            ui.ctx().request_repaint();
        } else if !ui.input(|i| i.pointer.primary_down()) && ui.data(|d| d.get_temp::<(f64, f64)>(id)) != self.timeline.selection {
            ui.data_mut(|d| d.insert_temp(id, (start_ms, end_ms)));
            ui.scroll_to_rect(egui::Rect::from_min_max(top, straight.rect.max), None);
        }
    }

    fn findings(&mut self, ui: &mut Ui, at_ms: f64) {
        let Some(doc) = &self.session.song else { return };
        let lines = &doc.sheet.lines;
        let mut seek = None;
        let mut map = false;
        let mut auto = false;
        section(ui, "Review", |ui| readout::review_counts(ui, doc));
        if doc.source.map_path.is_some() {
            let custom = !doc.track.is_empty();
            ui.horizontal(|ui| {
                let w = width(ui, 2);
                let button = ui.add_sized([w, 24.], Button::new(if custom { "Map + meter" } else { "Use map timing" }));
                map = if custom { button.on_hover_text(crate::controls::MAP_METER_TIP) } else { button }.clicked();
                auto = add_enabled(ui, !doc.analysis.lines.is_empty(), Button::new("Use detected").min_size(egui::vec2(w, 24.))).clicked();
            });
            if custom {
                ui.label(RichText::new("Map clears local patterns. Undo restores them.").size(12.).color(AMBER));
            }
            if doc.source.different == 1 {
                ui.colored_label(AMBER, "1 difficulty has other timing.");
            } else if doc.source.different > 1 {
                ui.colored_label(AMBER, format!("{} difficulties have other timing.", doc.source.different));
            }
        } else if !doc.analysis.lines.is_empty()
            && ui.add_sized([ui.available_width(), 24.], Button::new("Use detected timing")).on_hover_text("Return to the timing found in the song").clicked()
        {
            auto = true;
        }
        readout::attack_key(ui, &mut self.timeline.plain_waves);
        if lines.is_empty() {
            ui.colored_label(AMBER, "No beat grid yet");
            ui.label("Tap along or type the BPM. Seek to the first drum and press 1.");
        } else {
            seek = ui.push_id(std::sync::Arc::as_ptr(&doc.source), |ui| readout::lines(ui, lines, at_ms)).inner;
            let next = doc.checks.partition_point(|c| c.time_ms < at_ms - 1.);
            if let Some(check) = doc.checks.get(next).or_else(|| doc.checks.first()) {
                readout::check_prompt(ui, check);
            }
        }
        let has_checks = !doc.checks.is_empty();
        if map {
            self.session.use_map();
        }
        if auto {
            self.session.use_analysis();
        }
        if let Some(ms) = seek {
            self.session.seek(ms);
            self.timeline.follow();
        }
        ui.horizontal(|ui| {
            let w = width(ui, 2);
            if icon_button(ui, Symbol::Worst, "Worst spot", "Jump to the most doubtful spot", has_checks, false, true, w - 16., BUTTON_H).clicked() {
                self.check(true);
            }
            if icon_button(ui, Symbol::Next, "Next to check   N", "Listen every fourth bar and at doubtful spots", has_checks, false, true, w + 16., BUTTON_H)
                .clicked()
            {
                self.check(false);
            }
        });
    }

    fn tempo(&mut self, ui: &mut Ui, at_ms: f64, beat: Option<Beat>) {
        let compact = ui.available_width() < 260.;
        section(ui, "Tempo", |ui| {
            ui.spacing_mut().button_padding.x = if compact { 2. } else { 3. };
            if compact {
                ui.spacing_mut().item_spacing.x = 3.;
                ui.style_mut().override_font_id = Some(egui::FontId::proportional(12.));
            }
            ui.label(RichText::new("& meter").font(semibold(if compact { 12. } else { 14. })));
            // Whole song needs more space. Give From here the actual remainder so
            // this header cannot widen the rows below it into the scroll gutter.
            for (scope, label, remaining) in [(Scope::Song, "Whole song", 2), (Scope::FromHere, "From here", 1)] {
                let size = egui::vec2(width(ui, remaining), 24.);
                if ui.add(toggle(label, self.scope == scope).min_size(size)).clicked() {
                    self.scope = scope;
                }
            }
        });
        let scope = self.scope;
        ui.horizontal(|ui| {
            let mut bpm = self.bpm.unwrap_or_else(|| beat.map_or(120., |b| 60000. / b.beat_ms));
            let w = width(ui, 2);
            if ui.add_sized([w, 24.], DragValue::new(&mut bpm).speed(0.05).range(30.0..=600.0).fixed_decimals(3).suffix(" BPM")).changed() {
                self.bpm = Some(bpm);
            }
            if ui.add_sized([w, 24.], Button::new("Set BPM")).clicked() {
                self.session.edit(Edit::Tempo { at_ms, bpm, scope });
                self.bpm = None;
            }
        });
        if let Some(bpm) = self.hint
            && ui.button(format!("Use tap   {bpm:.2} BPM")).clicked()
        {
            self.session.edit(Edit::Tempo { at_ms, bpm, scope });
            self.hint = None;
            self.bpm = None;
        }
        ui.horizontal(|ui| {
            let mut meter = self.meter.unwrap_or_else(|| beat.map_or(4, |b| b.meter));
            let w = width(ui, 3);
            if ui
                .add_sized([w, 24.], DragValue::new(&mut meter).range(1..=32).prefix("Map ").suffix("/4"))
                .on_hover_text("Map beats per bar. For local signatures and click patterns, choose Accents.")
                .changed()
            {
                self.meter = Some(meter);
            }
            if ui.add_sized([w, 24.], Button::new("Set meter")).clicked() {
                self.session.edit(Edit::Meter { at_ms, meter, scope });
                self.meter = None;
            }
            if ui
                .add_enabled(self.picker.is_none() && self.preview.is_none(), Button::new(RichText::new("Accents").color(CYAN)).min_size(egui::vec2(w, 24.)))
                .on_hover_text("Local time signature and click accents")
                .clicked()
            {
                self.open_meter();
            }
        });
        ui.scope(|ui| {
            let inactive = &mut ui.visuals_mut().widgets.inactive;
            inactive.weak_bg_fill = CARD;
            inactive.bg_stroke = egui::Stroke::NONE;
            ui.horizontal(|ui| {
                let w = width(ui, 4);
                for (label, count) in [("Half", Count::Half), ("Double", Count::Double), ("3:2", Count::ThreeForTwo), ("2:3", Count::TwoForThree)] {
                    if ui.add_sized([w, 24.], Button::new(label)).clicked() {
                        self.session.edit(Edit::Count { at_ms, count, scope });
                        self.bpm = None;
                    }
                }
            });
            if ui.add_sized([ui.available_width(), 24.], Button::new("Half a beat later")).clicked() {
                self.session.edit(Edit::Count { at_ms, count: Count::Later, scope });
                self.bpm = None;
            }
        });
    }
}

#[cfg(test)]
#[test]
fn paused_inspector_shows_the_beat_that_lock_edits() {
    use dawsu_timing_session::Session;
    use egui_kittest::{
        Harness,
        kittest::{NodeT, Queryable},
    };

    let mut session = Session::silent(std::env::temp_dir().join(format!("timing-inspector-{}", std::process::id())));
    session.demo();
    session.seek(8480.);
    let mut h = Harness::builder()
        .with_size([320., 800.])
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut TimingApp| app.inspector(ui), TimingApp::new(session));
    h.run();
    assert!(!h.state().session.player.is_playing());
    let _ = h.get_by_label("Bar 5");
    let _ = h.get_by_label("Beat 1 of 4");
    assert!(h.query_all_by_role(egui::accesskit::Role::SpinButton).any(|n| n.accesskit_node().numeric_value() == Some(150.)));
    h.get_by_label("Lock").click();
    h.run();
    assert!(h.state().session.song.as_ref().unwrap().sheet.marks.iter().any(|m| m.locked && m.time_ms == 8500.));
    // The following beat at 16.100 s falls beyond the example's audio.
    h.state_mut().session.seek(15990.);
    h.run();
    h.get_by_label("Lock").click();
    h.run();
    assert!(h.state().session.song.as_ref().unwrap().sheet.marks.iter().any(|m| m.locked && m.time_ms == 15700.));
}

#[cfg(test)]
#[test]
fn compact_attack_key_toggles_only_the_wave_display() {
    use dawsu_timing_session::Session;
    use egui_kittest::{Harness, kittest::Queryable};

    let mut session = Session::silent(std::env::temp_dir().join("timing-attack-key"));
    session.demo();
    session.seek(8480.);
    let mut h = Harness::builder()
        .with_size([268., 600.])
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut TimingApp| app.inspector(ui), TimingApp::new(session));
    h.run();
    let at = h.state().session.player.position_ms();
    let lines = h.state().session.song.as_ref().unwrap().sheet.lines.clone();
    assert!(!h.state().timeline.plain_waves);
    for label in ["Low", "Mid", "Bright"] {
        let _ = h.get_by_label(label);
    }
    for label in ["Attack colors", "Confirm", "Lock", "Split", "Delete", "Earlier", "Later", "Worst spot", "Next to check   N"] {
        let rect = h.get_by_role_and_label(egui::accesskit::Role::Button, label).rect();
        assert!(rect.right() <= 268. && rect.bottom() <= 600., "{label}: {rect:?}");
    }
    for plain in [true, false] {
        h.get_by_label("Attack colors").click();
        h.run();
        assert_eq!(h.state().timeline.plain_waves, plain);
        assert_eq!(h.state().session.player.position_ms(), at);
        assert_eq!(h.state().session.song.as_ref().unwrap().sheet.lines, lines);
    }
}
