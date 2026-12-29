use super::{
    TimingApp,
    retime::plot::{Plot, Track},
    shell::Pick,
    theme::*,
};
use dawsu_timing_session::{CopyImpact, Document, Line, Source, preview_copy};
use eframe::egui::{self, Ui};
use std::sync::{Arc, mpsc};

pub(super) struct Preview {
    pub artist: String,
    pub title: String,
    pub difficulty: String,
    source: Arc<Source>,
    lines: Arc<[Line]>,
    shift: f64,
    revision: u64,
    plot: Plot,
    worker: Option<mpsc::Receiver<Result<CopyImpact, String>>>,
    pub(super) impact: Option<Result<CopyImpact, String>>,
}

impl Preview {
    fn new(d: &Document, shift: f64) -> Self {
        let mut p = Self {
            artist: d.source.artist.clone(),
            title: d.source.title.clone(),
            difficulty: String::new(),
            source: d.source.clone(),
            lines: d.sheet.lines.as_slice().into(),
            shift,
            revision: d.revision,
            plot: Plot::default(),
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
        self.plot = Plot::default();
    }
}

impl TimingApp {
    pub(super) fn open_preview(&mut self) {
        if let Some(d) = &self.session.song {
            let mut preview = Preview::new(d, self.session.shift_ms);
            if let Some(metadata) = &self.export_metadata {
                (preview.artist, preview.title, preview.difficulty) = metadata.clone();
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
            ui.set_width(704.);
            enabled_ui(ui, !pending, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Export timing");
                    ui.separator();
                    ui.colored_label(DIM, "Existing files are never overwritten.");
                });
                let compatible = doc.source.audio_path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("mp3") || ext.eq_ignore_ascii_case("ogg"));
                let ready = matches!(p.impact, Some(Ok(_)));
                let mut valid_name = true;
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
                    let before = doc.source.map_lines.as_slice();
                    let range = plot_range(before, lines, offset, doc.duration_ms);
                    let tracks = [Track::new(if map.is_some() { "Original" } else { "" }, before, 0.), Track::new(name, lines, offset)];
                    let height = (ctx.content_rect().height() - 478.).clamp(116., 166.);
                    p.plot.show(ui, tracks, range, height);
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
                    if !doc.is_demo {
                        ui.separator();
                        ui.horizontal_top(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(192.);
                                let label = ui.colored_label(CYAN, "Difficulty");
                                ui.add(egui::TextEdit::singleline(&mut p.difficulty).hint_text("Automatic name").desired_width(f32::INFINITY))
                                    .labelled_by(label.id);
                                ui.colored_label(DIM, if compatible { "Optional for .osu and .osz" } else { "Optional for .osu" });
                            });
                            if map.is_none() || compatible {
                                ui.vertical(|ui| {
                                    ui.colored_label(CYAN, if map.is_some() { "Artist and title for the .osz only" } else { "New difficulty" });
                                    for (name, value) in [("Artist", &mut p.artist), ("Title", &mut p.title)] {
                                        ui.horizontal(|ui| {
                                            let label = ui.label(name);
                                            ui.add_space((40. - label.rect.width()).max(0.));
                                            ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY)).labelled_by(label.id);
                                        });
                                    }
                                });
                            }
                        });
                        if let Err(message) = dawsu_timing_session::Session::validate_difficulty(&p.difficulty) {
                            valid_name = false;
                            ui.colored_label(RED, message);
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
                            enabled_ui(ui, !doc.is_demo && valid_name, |ui| {
                                if icon_button(
                                    ui,
                                    Symbol::Export,
                                    "Save as .osu...",
                                    "Save a new difficulty beside the song",
                                    ready,
                                    false,
                                    true,
                                    134.,
                                    BUTTON_H,
                                )
                                .clicked()
                                {
                                    pick = Some(Pick::Map);
                                }
                                if icon_button(
                                    ui,
                                    Symbol::File,
                                    "New .osz...",
                                    "Create an archive with the song and an empty difficulty",
                                    compatible,
                                    false,
                                    true,
                                    110.,
                                    BUTTON_H,
                                )
                                .clicked()
                                {
                                    pick = Some(Pick::Archive);
                                }
                            });
                            copy = icon_button(ui, Symbol::Copy, "Copy red lines", "Copy timing points to the clipboard", true, false, true, 132., BUTTON_H)
                                .clicked();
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
        for heading in ["", "Red lines", "First point", "BPM", "Meter", "First point change"] {
            ui.colored_label(DIM, heading);
        }
        ui.end_row();
        for (label, lines, offset, color) in [("Original", doc.source.map_lines.as_slice(), 0., VIOLET), (name, after, shift, CYAN)] {
            if label == "Original" && doc.source.map_path.is_none() {
                continue;
            }
            ui.colored_label(color, label);
            ui.monospace(lines.len().to_string());
            if let Some(first) = lines.first() {
                ui.monospace(format!("{:.3} ms", first.time_ms - offset));
                ui.monospace(format!("{:.3}", first.bpm()));
                ui.monospace(format!("{}/4", first.meter));
            } else {
                for _ in 0..3 {
                    ui.colored_label(DIM, "—");
                }
            }
            if label != "Original" && doc.source.map_path.is_some() {
                ui.colored_label(CYAN, first_change(&doc.source.map_lines, after, shift));
            } else {
                ui.colored_label(DIM, "—");
            }
            ui.end_row();
        }
    });
}

// A constant grid has no later tempo changes to inspect. Show the real offset
// at a useful scale, even if both first points lie beyond a short audio file.
fn plot_range(before: &[Line], after: &[Line], shift: f64, duration: f64) -> (f64, f64) {
    if let ([a], [b]) = (before, after) {
        let first = a.time_ms;
        let second = b.time_ms - shift;
        let gap = (second - first).abs();
        if gap >= 0.001 {
            let pad = (gap * 1.5).max(10.);
            return (first.min(second) - pad, first.max(second) + pad);
        }
    }
    let mut start = 0_f64;
    let mut end = duration.max(1.);
    for (points, offset) in [(before, 0.), (after, shift)] {
        if let (Some(first), Some(last)) = (points.first(), points.last()) {
            start = start.min(first.time_ms - offset);
            end = end.max(last.time_ms - offset + last.beat_ms);
        }
    }
    (start, end)
}

fn first_change(before: &[Line], after: &[Line], shift: f64) -> String {
    let (Some(a), Some(b)) = (before.first(), after.first()) else { return "—".into() };
    let delta = b.time_ms - shift - a.time_ms;
    if delta.abs() < 0.0005 { "Unchanged".into() } else { format!("{:.3} ms {}", delta.abs(), if delta < 0. { "earlier" } else { "later" }) }
}

#[test]
fn difficulty_name_controls_file_actions_only() {
    use egui::accesskit::Role;
    use egui_kittest::{
        Harness,
        kittest::{NodeT, Queryable},
    };
    let mut session = dawsu_timing_session::Session::silent(std::env::temp_dir().join(format!("timing-name-preview-{}", std::process::id())));
    session.demo();
    let mut app = TimingApp::new(session);
    app.export_metadata = Some(("Artist A".into(), "Title B".into(), "Hard".into()));
    app.open_preview();
    let mut h = Harness::builder()
        .with_size([1000., 600.])
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut TimingApp| app.show_preview(ui.ctx()), app);
    h.run();
    assert!(h.query_by_role_and_label(Role::TextInput, "Difficulty").is_none());
    // Keep this synthetic preview in memory without starting the file worker.
    let app = h.state_mut();
    let doc = app.session.song.as_mut().unwrap();
    doc.is_demo = false;
    Arc::make_mut(&mut doc.source).audio_path = "song.ogg".into();
    let p = app.preview.as_mut().unwrap();
    p.source = doc.source.clone();
    assert_eq!(p.difficulty, "Hard");
    p.impact = Some(Ok(CopyImpact { lines: p.lines.to_vec(), changed_sliders: 0, total_sliders: 0, extended: false }));
    for (name, invalid) in [("Bad/Name", true), ("", false)] {
        h.state_mut().preview.as_mut().unwrap().difficulty = name.into();
        h.step();
        h.run();
        let difficulty = h.get_by_role_and_label(Role::TextInput, "Difficulty").rect();
        for label in ["Artist", "Title"] {
            let field = h.get_by_role_and_label(Role::TextInput, label).rect();
            assert!(field.width() >= 400. && field.left() >= difficulty.right());
        }
        for label in ["Save as .osu...", "New .osz..."] {
            let button = h.get_by_label(label);
            assert_eq!(button.accesskit_node().is_disabled(), invalid);
            assert!(button.rect().top() >= difficulty.bottom() && button.rect().bottom() <= 600.);
        }
        assert!(!h.get_by_label("Copy red lines").accesskit_node().is_disabled());
    }
    let app = h.state_mut();
    let doc = app.session.song.as_mut().unwrap();
    let source = Arc::make_mut(&mut doc.source);
    source.audio_path = "song.wav".into();
    source.map_path = Some("map.osu".into());
    app.preview.as_mut().unwrap().source = doc.source.clone();
    h.step();
    h.run();
    assert!(h.query_by_role_and_label(Role::TextInput, "Difficulty").is_some());
    assert!(h.query_by_role_and_label(Role::TextInput, "Artist").is_none());
    assert!(h.get_by_label("New .osz...").accesskit_node().is_disabled());
}

#[test]
fn constant_tempo_focuses_on_the_real_first_points_even_beyond_audio() {
    let before = [Line::new(1345., 375., 4)];
    let sheet = [Line::new(1368., 375., 4)];
    let (a, b) = plot_range(&before, &sheet, 35., 132.);
    assert!(a < 1333. && b > 1345. && b - a <= 120.);
    assert_eq!(plot_range(&[], &[], 0., 132.), (0., 132.));
}

#[test]
fn first_point_delta_uses_output_time_once() {
    let before = [Line::new(1345., 375., 4)];
    let sheet = [Line::new(1368., 375., 4)];
    let output = [Line::new(1333., 375., 4)];
    assert_eq!(first_change(&before, &sheet, 35.), "12.000 ms earlier");
    assert_eq!(first_change(&before, &output, 0.), "12.000 ms earlier");
    assert_eq!(first_change(&[], &output, 0.), "—");
}
