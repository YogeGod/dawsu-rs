//! Local bar and click draft. Only Apply hands it to the session.
mod pattern;
mod sounds;
#[cfg(test)]
mod tests;

use super::{TimingApp, theme::*, timeline::edit_beat};
use dawsu_timing_session::{ClickKit, ClickSetup, Document, MeterChange, MeterTrack, Signature, SnapGrid, Source};
use eframe::egui::{self, Button, Key, RichText, Ui, vec2};
use std::sync::{Arc, Weak};

pub(super) struct Editor {
    source: Weak<Source>,
    revision: u64,
    original: (MeterTrack, ClickSetup),
    setup: ClickSetup,
    sounds: bool,
    click_only: bool,
    opened_at: f64,
    conflict: bool,
    draft: MeterTrack,
    base: Signature,
    anchor: f64,
    here: Option<f64>,
    here_meter: u8,
    grid: bool,
    selected: Option<usize>,
    pad: pattern::Pad,
    confirm: bool,
    error: Option<String>,
}

impl TimingApp {
    pub(super) fn open_meter(&mut self) {
        self.open_editor(false);
    }

    pub(super) fn open_click_sounds(&mut self) {
        self.open_editor(true);
    }

    fn open_editor(&mut self, sounds: bool) {
        let Some(doc) = self.session.song.as_ref() else { return };
        let now = self.session.player.position_ms();
        let selected = doc.track.changes.partition_point(|c| c.time_ms <= now).checked_sub(1);
        let mut editor = Editor {
            source: Arc::downgrade(&doc.source),
            revision: doc.revision,
            original: (doc.track.clone(), doc.click_setup),
            setup: doc.click_setup,
            sounds,
            click_only: false,
            opened_at: now,
            conflict: false,
            draft: doc.track.clone(),
            base: Signature::plain(4, 4),
            anchor: 0.,
            here: None,
            grid: self.timeline.snap_enabled,
            selected,
            here_meter: 4,
            pad: Default::default(),
            confirm: false,
            error: None,
        };
        editor.refresh_map(doc, self.timeline.divisor());
        self.meter_editor = Some(editor);
    }

    pub(super) fn show_meter(&mut self, ctx: &egui::Context) {
        let Some(mut editor) = self.meter_editor.take() else { return };
        let session = &mut self.session;
        let Some(doc) = session.song.as_ref().filter(|d| editor.source.as_ptr() == Arc::as_ptr(&d.source)) else {
            session.player.stop_click_audition();
            session.stop_meter_preview();
            return;
        };
        let has_timing = !doc.sheet.lines.is_empty();
        let (draft_label, draft_tip) = if doc.is_demo {
            ("Practice only · M / Shift+M", "Changes last only for this practice session.")
        } else {
            let label = if doc.source.map_path.is_some() { "Local draft for this map · M / Shift+M" } else { "Local draft for this song · M / Shift+M" };
            (
                label,
                "Each map keeps its own draft. If it has none, it copies only the click sounds from the song draft with matching audio. \
                     Export leaves click settings out of the .osu file.",
            )
        };
        if editor.revision != doc.revision {
            editor.refresh_map(doc, self.timeline.divisor());
            editor.conflict = editor.original.0 != doc.track || editor.original.1 != doc.click_setup;
            if editor.conflict {
                session.player.stop_click_audition();
                session.stop_meter_preview();
            }
        }
        let mut close = false;
        let response = modal(egui::Id::unique("local-meter")).show(ctx, |ui| {
            ui.set_width(864.);
            ui.spacing_mut().item_spacing = vec2(6., 6.);
            ui.spacing_mut().button_padding = vec2(7., 4.);
            ui.horizontal(|ui| {
                let (mark, _) = ui.allocate_exact_size(vec2(26., 20.), egui::Sense::hover());
                accent_motif(ui.painter(), mark.center(), 1.25);
                ui.heading("Time signature and accents");
                ui.separator();
                let was_sounds = editor.sounds;
                if ui.add(toggle("Pattern", !was_sounds)).clicked() {
                    editor.sounds = false;
                }
                if ui.add(toggle("Click sounds", was_sounds)).clicked() {
                    editor.sounds = true;
                }
                if was_sounds != editor.sounds {
                    session.player.stop_click_audition();
                }
                ui.colored_label(DIM, draft_label).on_hover_text(draft_tip);
            });
            ui.separator();
            let mut changed = false;
            if editor.sounds {
                let before = editor.setup;
                if let Some(level) = sounds::show(ui, &mut editor.setup) {
                    session.stop_meter_preview();
                    session.player.audition_click(editor.setup, level);
                }
                changed = before != editor.setup;
            } else {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(190.);
                        changed |= editor.sections(ui);
                    });
                    let (rule, _) = ui.allocate_exact_size(vec2(6., 310.), egui::Sense::hover());
                    ui.painter().vline(rule.center().x, rule.y_range(), (1., EDGE));
                    ui.vertical(|ui| {
                        ui.set_width(650.);
                        changed |= editor.controls(ui);
                    });
                });
            }
            if changed {
                editor.error = None;
                editor.confirm = false;
                session.player.stop_click_audition();
                session.stop_meter_preview();
            }
            ui.separator();
            if editor.conflict {
                ui.colored_label(AMBER, "The saved pattern or sounds changed. Cancel and reopen to edit the latest version.");
            } else if let Some(message) = &editor.error {
                ui.add(egui::Label::new(RichText::new(message).color(AMBER)).truncate()).on_hover_text(message);
            } else if editor.sounds {
                ui.colored_label(DIM, "These sounds apply to every section. Map beats use Strong and Normal.");
            } else {
                ui.colored_label(DIM, "Export keeps map timing by default. Choose Match bars for shorter beats or 3/4 + 4/4 for pairs of 7/8 bars.");
            }
            ui.horizontal(|ui| {
                let playing = session.previewing_meter();
                let time = editor.selected.map_or(editor.anchor, |i| editor.draft.changes[i].time_ms);
                let start = if playing { session.loop_range().map_or(time, |r| r.0) } else { time };
                let (icon, label, tip) = if playing {
                    (Symbol::Stop, "Stop preview", "Return to your previous position and playback settings (P).")
                } else {
                    (Symbol::Play, "Preview", "Loop the first bar of the song or selected section (P). Stop to return to your position.")
                };
                let preview = icon_button(ui, icon, label, tip, true, false, true, 116., BUTTON_H);
                if preview.clicked() || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::P)) {
                    session.player.stop_click_audition();
                    if playing {
                        session.stop_meter_preview();
                    } else {
                        editor.error = session.preview_meter_mix(&editor.draft, editor.setup, time, editor.click_only).err();
                    }
                }
                if ui
                    .add(toggle("Click only", editor.click_only).min_size(vec2(76., BUTTON_H)))
                    .on_hover_text("Mute the song during preview. Switch back to hear the mix.")
                    .clicked()
                {
                    editor.click_only = !editor.click_only;
                    session.set_preview_click_only(editor.click_only);
                }
                ui.separator();
                if has_timing {
                    ui.label(RichText::new(format!("From {}", clock(start))).monospace().color(if playing { PLAY } else { INK }));
                    let hint = if editor.selected.is_some() {
                        "P · Loops the first bar of this section · Stop restores playback"
                    } else {
                        "P · Loops the first bar of the song · Stop restores playback"
                    };
                    ui.colored_label(DIM, hint);
                } else {
                    ui.colored_label(DIM, "Set a beat to preview the first bar.");
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if enabled_ui(ui, !editor.conflict, |ui| primary(ui, "Apply")).inner.clicked() {
                        session.player.stop_click_audition();
                        session.stop_meter_preview();
                        match session.set_meter_and_sound(editor.draft.clone(), editor.setup) {
                            Ok(()) => close = true,
                            Err(e) => editor.error = Some(e),
                        }
                    }
                    close |= ui.button("Cancel").clicked();
                    ui.colored_label(DIM, "Esc");
                });
            });
        });
        if close || response.should_close() {
            session.player.stop_click_audition();
            session.stop_meter_preview();
        } else {
            self.meter_editor = Some(editor);
        }
    }
}

impl Editor {
    fn refresh_map(&mut self, doc: &Document, divisor: u8) {
        self.revision = doc.revision;
        let now = self.opened_at;
        let lines = &doc.sheet.lines;
        self.here =
            if self.grid { SnapGrid::new(lines, doc.duration_ms, divisor).nearest(now).map(|t| t.time_ms) } else { edit_beat(doc, now).map(|b| b.time_ms) };
        let first = lines.iter().find(|l| !l.omit_first_bar).or(lines.first());
        let index = lines.partition_point(|l| l.time_ms <= self.here.unwrap_or(now)).saturating_sub(1);
        self.base = Signature::plain(first.map_or(4, |l| l.meter.clamp(1, 32)), 4);
        self.anchor = first.map_or(0., |l| l.time_ms.max(0.));
        self.here_meter = lines.get(index).map_or(4, |l| l.meter.clamp(1, 32));
    }

    fn sections(&mut self, ui: &mut Ui) -> bool {
        let mut changed = false;
        ui.label(RichText::new("Applies until next change").font(semibold(13.)));
        ui.horizontal(|ui| {
            if ui.add(toggle("Whole song", self.selected.is_none())).clicked() {
                self.selected = None;
                changed = true;
            }
            if add_enabled(ui, self.here.is_some(), toggle("From here", self.selected.is_some())).clicked()
                && let Some(time_ms) = self.here
            {
                let i = self.draft.changes.partition_point(|c| c.time_ms < time_ms);
                let existing =
                    [i.checked_sub(1), Some(i)].into_iter().flatten().find(|&j| self.draft.changes.get(j).is_some_and(|c| (c.time_ms - time_ms).abs() < 1.));
                if let Some(j) = existing {
                    self.selected = Some(j);
                } else {
                    let signature = self.draft.at(time_ms).cloned().unwrap_or_else(|| Signature::plain(self.here_meter, 4));
                    self.draft.changes.insert(i, MeterChange { time_ms, signature });
                    self.selected = Some(i);
                }
                changed = true;
            }
        });
        if let Some(ms) = self.here {
            ui.colored_label(DIM, format!("{} · {}", if self.grid { "Grid" } else { "Map beat" }, clock(ms)));
        } else {
            ui.colored_label(DIM, "No map beat here");
        }
        let base = self.draft.whole.as_ref().map_or_else(|| "Map".to_owned(), |s| format!("{}/{}", s.numerator, s.denominator));
        ui.label(format!("Song · {base}    Changes · {}", self.draft.changes.len()));
        egui::ScrollArea::vertical().max_height(142.).auto_shrink([false, false]).show_rows(ui, 24., self.draft.changes.len(), |ui, range| {
            for i in range {
                let c = &self.draft.changes[i];
                let label = format!("{}    {}/{}", clock(c.time_ms), c.signature.numerator, c.signature.denominator);
                if ui.add_sized([168., 24.], Button::new(label).selected(self.selected == Some(i))).clicked() {
                    self.selected = Some(i);
                    changed = true;
                }
            }
        });
        if add_enabled(ui, self.selected.is_some(), Button::new("Remove change")).clicked()
            && let Some(i) = self.selected.take()
        {
            self.draft.changes.remove(i);
            changed = true;
        }
        if self.confirm {
            ui.horizontal(|ui| {
                if ui.button("Clear all changes").clicked() {
                    self.draft = MeterTrack::default();
                    self.selected = None;
                    changed = true;
                }
                if ui.button("Keep").clicked() {
                    self.confirm = false;
                }
            });
        } else if add_enabled(ui, !self.draft.is_empty(), Button::new("Reset to map")).clicked() {
            self.confirm = true;
        }
        if changed {
            self.pad = Default::default();
        }
        changed
    }

    fn controls(&mut self, ui: &mut Ui) -> bool {
        let mut sig = self.selected.map(|i| &self.draft.changes[i].signature).or(self.draft.whole.as_ref()).unwrap_or(&self.base).clone();
        let before = sig.clone();
        let mut preset = false;
        let scope = self.selected.map_or_else(|| "Song start".to_owned(), |i| clock(self.draft.changes[i].time_ms));
        ui.horizontal(|ui| {
            ui.colored_label(CYAN, RichText::new(format!("Meter {}/{}", sig.numerator, sig.denominator)).font(semibold(19.)));
            ui.label(format!("{scope}   ·   {} clicks per bar", sig.accents.len()));
            ui.separator();
            for (n, d, label) in [(4, 4, "4/4"), (5, 8, "5/8"), (6, 8, "6/8"), (7, 8, "7/8")] {
                if ui.button(label).clicked() {
                    sig = Signature::plain(n, d);
                    preset = true;
                }
            }
        });
        ui.horizontal(|ui| {
            let old = sig.numerator;
            stepper(ui, "Beats", &mut sig.numerator, 32);
            for (d, label) in [(4, "/4"), (8, "/8"), (16, "/16"), (32, "/32")] {
                if ui.add(toggle(label, sig.denominator == d)).clicked() {
                    sig.denominator = d;
                }
            }
            ui.separator();
            let max = max_clicks(sig.numerator, sig.denominator);
            let mut count = if sig.accents.len() == usize::from(old) { sig.numerator } else { sig.accents.len() as u8 }.min(max);
            stepper(ui, "Clicks", &mut count, max);
            sig.accents.resize(usize::from(count), 2);
        });
        ui.horizontal(|ui| {
            ui.label("Groups");
            let active = matching_group(sig.numerator, &sig.accents);
            for &(label, starts) in groups(sig.numerator) {
                if ui.add(toggle(label, active == Some(starts))).clicked() {
                    sig = Signature::plain(sig.numerator, sig.denominator);
                    for &step in starts {
                        sig.accents[step] = 3;
                    }
                }
            }
            if ui.add(toggle("Even", sig.accents.iter().all(|&level| level == 2))).clicked() {
                sig.accents.fill(2);
            }
            if ui.button("Reset pattern").clicked() {
                sig = Signature::plain(sig.numerator, sig.denominator);
            }
        });
        ui.colored_label(DIM, "Drag across steps to paint accents. Changing the click count keeps the meter.");
        self.pad.show(ui, sig.numerator, &mut sig.accents);
        if sig == before && !preset {
            return false;
        }
        if let Some(i) = self.selected {
            self.draft.changes[i].signature = sig;
        } else {
            self.draft.whole = Some(sig);
        }
        true
    }
}

fn max_clicks(n: u8, d: u8) -> u8 {
    (u16::from(n) * 32 / u16::from(d)).min(32) as u8
}

fn stepper(ui: &mut Ui, label: &str, value: &mut u8, max: u8) {
    ui.label(label);
    if add_enabled(ui, *value > 1, Button::new("−")).accessible_name(format!("Fewer {label}")).clicked() {
        *value -= 1;
    }
    ui.monospace(format!("{value:02}"));
    if add_enabled(ui, *value < max, Button::new("+")).accessible_name(format!("More {label}")).clicked() {
        *value += 1;
    }
}

fn matching_group(n: u8, levels: &[u8]) -> Option<&'static [usize]> {
    if levels.len() != usize::from(n) || levels.first() != Some(&4) {
        return None;
    }
    groups(n)
        .iter()
        .find_map(|&(_, starts)| levels.iter().enumerate().skip(1).all(|(i, &level)| level == if starts.contains(&i) { 3 } else { 2 }).then_some(starts))
}

fn groups(n: u8) -> &'static [(&'static str, &'static [usize])] {
    match n {
        5 => &[("2+3", &[2]), ("3+2", &[3])],
        6 => &[("3+3", &[3]), ("2+2+2", &[2, 4])],
        7 => &[("2+2+3", &[2, 4]), ("3+2+2", &[3, 5]), ("2+3+2", &[2, 5])],
        9 => &[("3+3+3", &[3, 6])],
        12 => &[("3+3+3+3", &[3, 6, 9])],
        _ => &[],
    }
}
