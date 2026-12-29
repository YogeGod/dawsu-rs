use super::{TimingApp, shell::Pick, theme::*};
use dawsu_timing_session::{CopyImpact, Document, Line, Source, preview_copy};
use eframe::egui::{self, Stroke, Ui, pos2, vec2};
use std::sync::{Arc, mpsc};

pub(super) struct Preview {
    pub artist: String,
    pub title: String,
    source: Arc<Source>,
    lines: Arc<[Line]>,
    shift: f64,
    revision: u64,
    worker: Option<mpsc::Receiver<Result<CopyImpact, String>>>,
    pub(super) impact: Option<Result<CopyImpact, String>>,
}

impl Preview {
    fn new(d: &Document, shift: f64) -> Self {
        let mut p = Self {
            artist: d.source.artist.clone(),
            title: d.source.title.clone(),
            source: d.source.clone(),
            lines: d.sheet.lines.as_slice().into(),
            shift,
            revision: d.revision,
            worker: None,
            impact: None,
        };
        if !d.is_demo && !p.lines.is_empty() {
            let (tx, rx) = mpsc::channel();
            let source = p.source.clone();
            let lines = p.lines.clone();
            match std::thread::Builder::new().name("Timing copy preview".into()).spawn(move || {
                let _ = tx.send(preview_copy(&source, &lines, shift));
            }) {
                Ok(_) => p.worker = Some(rx),
                Err(e) => p.impact = Some(Err(e.to_string())),
            }
        }
        p
    }

    pub(super) fn matches(&self, d: &Document, shift: f64) -> bool {
        Arc::ptr_eq(&self.source, &d.source) && self.shift == shift && self.lines.as_ref() == d.sheet.lines.as_slice()
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.worker else { return };
        self.impact = Some(match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Disconnected) => Err("The copy preview stopped unexpectedly.".into()),
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(33));
                return;
            }
        });
        self.worker = None;
    }
}

impl TimingApp {
    pub(super) fn open_preview(&mut self) {
        if let Some(d) = &self.session.song {
            let mut preview = Preview::new(d, self.session.shift_ms);
            if let Some(metadata) = &self.export_metadata {
                (preview.artist, preview.title) = metadata.clone();
            }
            self.preview = Some(preview);
        }
    }
    pub(super) fn copy(&mut self, ctx: &egui::Context) {
        match self.session.timing_text() {
            Ok(text) => {
                ctx.copy_text(text);
                self.session.message = "Red lines copied to the clipboard.".into();
            }
            Err(error) => self.session.error = Some(error),
        }
    }

    pub(super) fn show_preview(&mut self, ctx: &egui::Context) {
        let Some(p) = &mut self.preview else { return };
        let Some(doc) = &self.session.song else { return };
        if (p.revision != doc.revision || p.shift != self.session.shift_ms) && !p.matches(doc, self.session.shift_ms) {
            self.session.error = Some("The timing changed. Open Export again to review it.".into());
            self.preview = None;
            return;
        }
        p.revision = doc.revision;
        p.poll(ctx);
        let mut pick = None;
        let mut copy = false;
        let mut close = false;
        let pending = self.picker.is_some();
        let response = modal(egui::Id::unique("export")).show(ctx, |ui| {
            ui.set_width(620.);
            enabled_ui(ui, !pending, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Export timing");
                    ui.separator();
                    ui.colored_label(DIM, "Existing files are never overwritten.");
                });
                let compatible = doc.source.audio_path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("mp3") || ext.eq_ignore_ascii_case("ogg"));
                let ready = matches!(p.impact, Some(Ok(_)));
                egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 126.).max(120.)).show(ui, |ui| {
                    let map = doc.source.map_path.as_deref();
                    if let Some(name) = map.and_then(|path| path.file_name()) {
                        let label = format!("Difficulty · {}", name.to_string_lossy());
                        ui.add(egui::Label::new(label).truncate());
                    }
                    let impact = p.impact.as_ref().and_then(|result| result.as_ref().ok());
                    let (name, lines, offset) = match impact {
                        Some(result) => (".osu", result.lines.as_slice(), 0.),
                        None => ("Sheet", p.lines.as_ref(), p.shift),
                    };
                    comparison(ui, doc, name, lines, offset);
                    picture(ui, doc, name, lines, offset);
                    if let Some(Err(error)) = &p.impact {
                        ui.colored_label(RED, format!("Cannot save as .osu. {error}"));
                    } else if p.worker.is_some() {
                        ui.colored_label(DIM, "Checking the .osu timing…");
                    }
                    ui.horizontal(|ui| {
                        ui.colored_label(DIM, format!("osu! shift  {:+.3} ms", self.session.shift_ms));
                        ui.separator();
                        ui.label("Map time = sound time minus shift");
                    });
                    ui.separator();
                    if map.is_some() {
                        ui.label("Save the .osu copy beside the original to reuse its song, assets, artist and title.");
                        if let Some(impact) = impact {
                            if impact.changed_sliders > 0 {
                                ui.colored_label(
                                    AMBER,
                                    format!(
                                        "{} of {} sliders may change duration or tail sounds. Hit object starts stay fixed.",
                                        impact.changed_sliders, impact.total_sliders
                                    ),
                                );
                            } else {
                                ui.label("All hit object starts stay fixed. No sliders change tempo at their start.");
                            }
                            if impact.extended {
                                ui.colored_label(AMBER, "The .osu starts whole bars earlier to cover existing notes or timing points.");
                                ui.label(format!("The .osz and Copy red lines keep the first point at {:.0} ms.", (p.lines[0].time_ms - p.shift).round()));
                            }
                        }
                    } else if !doc.is_demo {
                        ui.label("Save the empty .osu beside the song so osu! can find the audio.");
                    }
                    if doc.is_demo {
                        ui.colored_label(AMBER, "Open your own song to save a file. You can copy the example timing.");
                    } else if !compatible {
                        ui.colored_label(AMBER, "An .osz needs an MP3 or OGG song.");
                    } else {
                        ui.colored_label(DIM, "Save the .osz outside the original folder. It contains the song and one empty difficulty.");
                    }
                    if !doc.is_demo && (map.is_none() || compatible) {
                        ui.separator();
                        ui.colored_label(CYAN, if map.is_some() { "Artist and title for the .osz only" } else { "New difficulty" });
                        for (name, value) in [("Artist", &mut p.artist), ("Title", &mut p.title)] {
                            ui.horizontal(|ui| {
                                let label = ui.label(name);
                                ui.add_space((40. - label.rect.width()).max(0.));
                                ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY)).labelled_by(label.id);
                            });
                        }
                    }
                    if doc.sheet.lines.is_empty() {
                        ui.colored_label(AMBER, "Set a tempo before exporting.");
                    }
                    if let Some(err) = &self.session.error {
                        ui.add(egui::Label::new(egui::RichText::new(err).color(RED)).truncate());
                    }
                });
                ui.add_space(7.);
                ui.horizontal(|ui| {
                    close = ui.button("Close").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        enabled_ui(ui, !doc.sheet.lines.is_empty(), |ui| {
                            enabled_ui(ui, !doc.is_demo, |ui| {
                                if enabled_ui(ui, ready, |ui| primary(ui, "Save as .osu...")).inner.clicked() {
                                    pick = Some(Pick::Map);
                                }
                                if add_enabled(ui, compatible, egui::Button::new("New .osz...")).clicked() {
                                    pick = Some(Pick::Archive);
                                }
                            });
                            copy = ui.button("Copy red lines").clicked();
                        });
                    });
                });
            });
        });
        if let Some(kind) = pick {
            self.pick(ctx, kind);
        } else if copy {
            self.copy(ctx);
            self.preview = None;
        } else if !pending && (close || response.should_close()) {
            self.preview = None;
        }
    }
}

fn comparison(ui: &mut Ui, doc: &Document, name: &str, after: &[Line], shift: f64) {
    egui::Grid::new("timing comparison").spacing([18., 3.]).show(ui, |ui| {
        for heading in ["", "Red lines", "First point", "BPM", "Meter"] {
            ui.colored_label(DIM, heading);
        }
        ui.end_row();
        for (label, lines, offset, color) in [("Original", doc.source.map_lines.as_slice(), 0., DIM), (name, after, shift, CYAN)] {
            if label == "Original" && doc.source.map_path.is_none() {
                continue;
            }
            ui.colored_label(color, label);
            ui.monospace(lines.len().to_string());
            if let Some(first) = lines.first() {
                ui.monospace(format!("{:.3} ms", first.time_ms - offset));
                ui.monospace(format!("{:.3}", first.bpm()));
                ui.monospace(format!("{}/4", first.meter));
            }
            ui.end_row();
        }
    });
}

// Both strips use the map clock and the same vertical tempo scale.
// Sample at display resolution so even a dense live recording stays cheap.
fn picture(ui: &mut Ui, d: &Document, name: &str, after: &[Line], shift: f64) {
    let before = &d.source.map_lines;

    let duration = d.duration_ms.max(1.);
    let at = |lines: &[Line], t: f64| lines.get(lines.partition_point(|l| l.time_ms <= t).saturating_sub(1)).map(Line::bpm);
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    let traces = [("Original", before.as_slice(), 0., DIM), (name, after, shift, CYAN)];
    for (_, lines, offset, _) in traces {
        for i in 0..=500 {
            if let Some(bpm) = at(lines, duration * f64::from(i) / 500. + offset) {
                low = low.min(bpm);
                high = high.max(bpm);
            }
        }
    }
    for (name, lines, offset, color) in traces {
        if lines.is_empty() {
            continue;
        }
        let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(r, RADIUS_SMALL, BG);
        painter.text(r.left_center() + vec2(8., 0.), egui::Align2::LEFT_CENTER, name, semibold(13.), color);
        let x = r.left() + 76.;
        let w = r.width() - 86.;
        let mut points = Vec::<egui::Pos2>::new();
        let mut index = 0;
        for i in 0..=500 {
            let f = i as f32 / 500.;
            let ms = duration * f64::from(f) + offset;
            let next = lines.partition_point(|l| l.time_ms <= ms);
            let bpm = lines[next.saturating_sub(1)].bpm();
            let pt = pos2(x + w * f, r.center().y - 24. * ((bpm - (low + high) * 0.5) / (high - low).max(1.)) as f32);
            if next != index {
                painter.vline(pt.x, r.top() + 4.0..=r.bottom() - 4., Stroke::new(1., RED));
            }
            index = next;
            if let Some(prev) = points.last()
                && prev.y != pt.y
            {
                points.push(pos2(pt.x, prev.y));
                points.push(pt);
            } else if i == 0 || i == 500 {
                points.push(pt);
            }
        }
        painter.line(points, Stroke::new(2., color));
        if let Some(mouse) = response.hover_pos() {
            let ms = f64::from(((mouse.x - x) / w).clamp(0., 1.)) * duration;
            let l = lines[lines.partition_point(|l| l.time_ms <= ms + offset).saturating_sub(1)];
            response.on_hover_text(format!("{}   {:.3} BPM   {}/4", clock(l.time_ms - offset), l.bpm(), l.meter));
        }
    }
}
