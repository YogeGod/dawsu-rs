use super::{
    TimingApp,
    retime::plot::{Plot, Track},
    shell::Pick,
    theme::*,
};
#[cfg(test)]
use dawsu_timing_session::export_lines;
use dawsu_timing_session::{CopyImpact, Document, Line, MeterExport, MeterTrack, Source, export_file_lines, preview_copy};
use eframe::egui::{self, Ui};
use std::sync::{Arc, mpsc};

mod meter;
use meter::Pair;
#[cfg(test)]
mod tests;

struct Projection {
    copy_text: Option<String>,
    impact: CopyImpact,
    first_ms: f64,
    pair: Option<Pair>,
}

pub(super) struct Preview {
    copy_text: Option<String>,
    pub mode: MeterExport,
    track: Arc<MeterTrack>,
    first_ms: Option<f64>,
    pair: Option<Pair>,
    hints: meter::Hints,
    original_meter: String,
    sheet_meter: String,
    output_meter: String,
    pub artist: String,
    pub title: String,
    pub difficulty: String,
    source: Arc<Source>,
    lines: Arc<[Line]>,
    shift: f64,
    revision: u64,
    plot: Plot,
    worker: Option<mpsc::Receiver<Result<Projection, String>>>,
    pub(super) impact: Option<Result<CopyImpact, String>>,
}

impl Preview {
    fn new(d: &Document, shift: f64) -> Self {
        let mut p = Self {
            copy_text: None,
            mode: MeterExport::Map,
            track: Arc::new(d.track.clone()),
            first_ms: None,
            pair: None,
            hints: meter::Hints::new(&d.track),
            original_meter: meter_summary(&d.source.map_lines),
            sheet_meter: meter_summary(&d.sheet.lines),
            output_meter: String::new(),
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

        p.start(d, MeterExport::Map);
        p
    }

    fn start(&mut self, d: &Document, mode: MeterExport) {
        // Replacing the receiver prevents an earlier mode from publishing a late answer.
        self.worker = None;
        self.copy_text = None;
        self.impact = None;
        self.output_meter.clone_from(&self.sheet_meter);
        self.plot = Plot::default();
        self.mode = mode;
        self.pair = None;
        self.first_ms = self.lines.first().map(|l| (l.time_ms - self.shift).round());
        if self.lines.is_empty() || (d.is_demo && mode == MeterExport::Map) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let source = self.source.clone();
        let lines = self.lines.clone();
        let track = self.track.clone();
        let shift = self.shift;
        let duration = d.duration_ms;
        let pair = if mode == MeterExport::Split7 { Pair::local(d) } else { None };
        match std::thread::Builder::new().name("Timing copy preview".into()).spawn(move || {
            let project = || {
                let converted;
                let output = if mode == MeterExport::Map {
                    lines.as_ref()
                } else {
                    converted = export_file_lines(&lines, &track, duration, mode, shift)?;
                    converted.as_slice()
                };
                let first_ms = (output.first().ok_or("Set a tempo before exporting.")?.time_ms - shift).round();
                // Map copies can extend the first bar. Clipboard timing uses the original converted points.
                let copy_text = (mode != MeterExport::Map).then(|| dawsu_timing_session::timing_text(output, shift)).transpose()?;
                let impact = preview_copy(&source, output, shift)?;
                Ok(Projection { copy_text, impact, first_ms, pair: pair.map(|pair| pair.with_split(output)) })
            };
            let _ = tx.send(project());
        }) {
            Ok(_) => self.worker = Some(rx),
            Err(e) => self.impact = Some(Err(e.to_string())),
        }
    }

    pub(super) fn matches(&self, d: &Document, shift: f64) -> bool {
        Arc::ptr_eq(&self.source, &d.source) && self.shift == shift && self.lines.as_ref() == d.sheet.lines.as_slice() && self.track.as_ref() == &d.track
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.worker else { return };
        self.impact = Some(match rx.try_recv() {
            Ok(result) => result.map(|projection| {
                self.first_ms = Some(projection.first_ms);
                self.copy_text = projection.copy_text;
                self.pair = projection.pair;
                self.output_meter = output_summary(&projection.impact.lines, self.mode);
                projection.impact
            }),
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
        self.copy_result(ctx, self.session.timing_text());
    }

    fn copy_result(&mut self, ctx: &egui::Context, result: Result<String, String>) {
        match result {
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
            let body_height = (ctx.content_rect().height() - 126.).clamp(240., 560.);
            enabled_ui(ui, !pending, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Export timing");
                    ui.separator();
                    ui.colored_label(DIM, "Existing files are never overwritten.");
                });
                let compatible = doc.source.audio_path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("mp3") || ext.eq_ignore_ascii_case("ogg"));
                let options_top = ui.cursor().top();
                if !p.track.is_empty() {
                    p.meter_options(ui, doc);
                }
                let ready = matches!(p.impact, Some(Ok(_)));
                let converted = p.mode != MeterExport::Map;
                match &p.impact {
                    Some(Err(error)) if !converted => {
                        ui.colored_label(RED, format!("Cannot save as .osu. {error}"));
                    }
                    Some(Err(error)) => {
                        ui.colored_label(RED, error);
                    }
                    None if p.worker.is_some() => {
                        ui.colored_label(DIM, if converted { "Checking converted timing…" } else { "Checking the .osu timing…" });
                    }
                    Some(Ok(impact)) => {
                        if let Some(pair) = &p.pair {
                            pair.show(ui);
                        }
                        if doc.source.map_path.is_some() {
                            ui.horizontal(|ui| {
                                ui.colored_label(DIM, ".osu copy");
                                slider_warning(ui, impact);
                            });
                        }
                    }
                    _ => {}
                }
                if doc.sheet.lines.is_empty() {
                    ui.colored_label(AMBER, "Set a tempo before exporting.");
                }
                if let Some(err) = &self.session.error {
                    ui.add(egui::Label::new(egui::RichText::new(err).color(RED)).truncate()).on_hover_text(err);
                }
                // Keep the mode selector, metadata and footer anchored as the worker changes the middle.
                let fields_height = if doc.is_demo { 0. } else { 126. };
                let options_height = ui.cursor().top() - options_top;
                let height = (body_height - options_height - fields_height).max(64.);
                let map = doc.source.map_path.as_deref();
                egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(height).show(ui, |ui| {
                    if let Some(name) = map.and_then(|path| path.file_name()) {
                        let label = format!("Difficulty · {}", name.to_string_lossy());
                        ui.add(egui::Label::new(label).truncate());
                    }
                    let impact = p.impact.as_ref().and_then(|result| result.as_ref().ok());
                    if !converted || ready {
                        let (name, lines, offset) = match impact {
                            Some(result) => (".osu", result.lines.as_slice(), 0.),
                            None => ("Sheet", p.lines.as_ref(), p.shift),
                        };
                        comparison(ui, doc, name, lines, offset, [&p.original_meter, &p.output_meter]);
                        let before = doc.source.map_lines.as_slice();
                        let range = plot_range(before, lines, offset, doc.duration_ms);
                        let tracks = [Track::new(if map.is_some() { "Original" } else { "" }, before, 0.), Track::new(name, lines, offset)];
                        let height = (ctx.content_rect().height() - 478. - options_height).clamp(104., 166.);
                        p.plot.show(ui, tracks, range, height);
                    }
                    ui.horizontal(|ui| {
                        ui.colored_label(DIM, format!("osu! shift  {:+.3} ms", self.session.shift_ms));
                        ui.separator();
                        ui.label("Map time = sound time minus shift");
                    });
                    ui.separator();
                    if map.is_some() {
                        ui.label("Save the .osu copy beside the original to reuse its song, assets, artist and title.");
                        if impact.is_some_and(|i| i.extended)
                            && let Some(first_ms) = p.first_ms
                        {
                            ui.colored_label(AMBER, "The .osu starts whole bars earlier to cover existing notes or timing points.");
                            ui.label(format!("The .osz and Copy red lines keep the first point at {first_ms:.0} ms."));
                        }
                    } else if !doc.is_demo {
                        ui.label("Save the empty .osu beside the song so osu! can find the audio.");
                    }
                    if doc.is_demo {
                        ui.colored_label(AMBER, "Open your own song to save a file. You can copy the example timing.");
                    } else if compatible {
                        ui.colored_label(DIM, "Save the .osz outside the original folder. It contains the song and one empty difficulty.");
                    }
                });
                let mut valid_name = true;
                if !doc.is_demo {
                    ui.add_space((options_top + body_height - fields_height - ui.cursor().top()).max(0.));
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
                    } else if !compatible {
                        ui.colored_label(AMBER, "An .osz needs an MP3 or OGG song.");
                    }
                }
                ui.add_space((options_top + body_height + 7. - ui.cursor().top()).max(0.));
                ui.horizontal(|ui| {
                    close = ui.button("Close").clicked();
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        enabled_ui(ui, !doc.sheet.lines.is_empty() && (!converted || ready), |ui| {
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
                            copy = icon_button(
                                ui,
                                Symbol::Copy,
                                "Copy red lines",
                                "Copy timing points to the clipboard",
                                !converted || p.copy_text.is_some(),
                                false,
                                true,
                                132.,
                                BUTTON_H,
                            )
                            .clicked();
                        });
                    });
                });
            });
        });
        if (copy || pick.is_some()) && !p.matches(doc, self.session.shift_ms) {
            self.session.error = Some("The timing changed. Open Export again to review it.".into());
            self.preview = None;
        } else if let Some(kind) = pick {
            self.pick(ctx, kind);
        } else if copy {
            let text = if p.mode == MeterExport::Map {
                self.session.timing_text()
            } else {
                p.copy_text.take().ok_or_else(|| "Wait for the converted timing before copying.".into())
            };
            self.copy_result(ctx, text);
            self.preview = None;
        } else if !pending && (close || response.should_close()) {
            self.preview = None;
        }
    }
}

fn slider_warning(ui: &mut Ui, impact: &CopyImpact) {
    if impact.changed_sliders == 1 && impact.total_sliders == 1 {
        ui.colored_label(AMBER, "1 slider may change duration or tail sounds. Hit object starts stay fixed.");
    } else if impact.changed_sliders > 0 {
        ui.colored_label(
            AMBER,
            format!("{} of {} sliders may change duration or tail sounds. Hit object starts stay fixed.", impact.changed_sliders, impact.total_sliders),
        );
    } else {
        ui.label("0 sliders change tempo at their start. Hit object starts stay fixed.");
    }
}

fn has_split_pair(lines: &[Line]) -> bool {
    // A tempo change inside a bar is not a new downbeat.
    let mut previous = None;
    for line in lines.iter().filter(|l| !l.omit_first_bar) {
        if previous == Some(3) && line.meter == 4 {
            return true;
        }
        previous = Some(line.meter);
    }
    false
}

const PAIR_LABEL: &str = "3/4\u{a0}+\u{a0}4/4";

fn meter_summary(lines: &[Line]) -> String {
    output_summary(lines, MeterExport::Map)
}

fn output_summary(lines: &[Line], mode: MeterExport) -> String {
    let Some(first) = lines.first() else {
        return "—".into();
    };
    if lines.iter().all(|line| line.meter == first.meter) {
        format!("{}/4", first.meter)
    } else if lines.len().is_multiple_of(2)
        && lines.as_chunks::<2>().0.iter().all(|pair| pair[0].meter == 3 && pair[1].meter == 4)
        && (mode != MeterExport::Split7 || lines.iter().all(|l| !l.omit_first_bar))
    {
        // Keep the pair together in the narrow comparison column.
        PAIR_LABEL.into()
    } else if mode == MeterExport::Split7 && has_split_pair(lines) {
        format!("{PAIR_LABEL} …")
    } else {
        format!("{}/4 …", first.meter)
    }
}

fn comparison(ui: &mut Ui, doc: &Document, name: &str, after: &[Line], shift: f64, meters: [&str; 2]) {
    egui::Grid::new("timing comparison").spacing([18., 3.]).show(ui, |ui| {
        for heading in ["", "Red lines", "First point", "BPM", "Meter", "First offset change"] {
            ui.colored_label(DIM, heading);
        }
        ui.end_row();
        for (label, lines, offset, color, meter) in
            [("Original", doc.source.map_lines.as_slice(), 0., VIOLET, meters[0]), (name, after, shift, CYAN, meters[1])]
        {
            if label == "Original" && doc.source.map_path.is_none() {
                continue;
            }
            ui.colored_label(color, label);
            ui.monospace(lines.len().to_string());
            if let Some(first) = lines.first() {
                ui.monospace(format!("{:.3} ms", first.time_ms - offset));
                ui.monospace(format!("{:.3}", first.bpm()));
                ui.monospace(meter);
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
