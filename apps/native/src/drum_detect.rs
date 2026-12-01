//! The drum hit detection window (MAP.md W4-2, Tauri `DrumDetectWindow` and `lib/drum.js`): pick
//! the song or a drum stem, the lanes kicks and snares go to and how picky detection is, review the
//! detected hits (each checked or not, where it lands), listen from one, and Apply the checked ones.
//! Every step is the backend's own call (`start_drum_detection`, `set_drum_options`,
//! `listen_drum_detection`, `apply_drum_detection`), as the Tauri drum window answers.

use dawsu_application::{Application, Drum, DrumDetectState, DrumRow, DrumSource, GRIDS, MAX_OBJECT_MS, ObjectKind, RowLands, presentation};
use eframe::egui::{self, RichText};
use std::collections::HashMap;
use std::path::PathBuf;

/// Where a hit lands, as the window names it (Tauri `lands`).
pub fn lands_key(lands: RowLands) -> &'static str {
    match lands {
        RowLands::Object(ObjectKind::Circle) => "circle",
        RowLands::Object(ObjectKind::SliderHead) => "sliderHead",
        RowLands::Object(ObjectKind::SliderRepeat) => "sliderRepeat",
        RowLands::Object(ObjectKind::SliderEnd) => "sliderEnd",
        RowLands::Object(ObjectKind::SpinnerEnd) => "spinnerEnd",
        RowLands::Grid => "grid",
        RowLands::Flagged => "flagged",
        RowLands::Duplicate => "duplicate",
        RowLands::NoLane => "noLane",
    }
}

/// `landsText`.
pub fn lands_text(lands: &str) -> &str {
    match lands {
        "circle" => "Circle",
        "sliderHead" => "Slider head",
        "sliderRepeat" => "Slider repeat",
        "sliderEnd" => "Slider end",
        "spinnerEnd" => "Spinner end",
        "grid" => "Grid line",
        "flagged" => "Too far from the grid",
        "duplicate" => "Already there",
        "noLane" => "No lane picked",
        other => other,
    }
}

/// A review row as the window holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    pub kick: bool,
    pub time: f64,
    pub strength: f64,
    pub lands: &'static str,
}

impl Row {
    fn of(row: &DrumRow) -> Self {
        Row { id: row.id.clone(), kick: row.drum == Drum::Kick, time: row.time, strength: row.strength, lands: lands_key(row.lands) }
    }
    fn on_object(&self) -> bool {
        matches!(self.lands, "circle" | "sliderHead" | "sliderRepeat" | "sliderEnd" | "spinnerEnd")
    }
    /// `canCheck`: a hit already there, or one whose drum has no lane, can't be added.
    pub fn can_check(&self) -> bool {
        self.lands != "duplicate" && self.lands != "noLane"
    }
}

/// `isChecked`: the mapper's own tick, else the default (on an object or a grid line).
pub fn is_checked(row: &Row, overrides: &HashMap<String, bool>) -> bool {
    row.can_check() && overrides.get(&row.id).copied().unwrap_or(row.on_object() || row.lands == "grid")
}

/// `ticked`: the ids of the checked hits.
pub fn ticked(rows: &[Row], overrides: &HashMap<String, bool>) -> Vec<String> {
    rows.iter().filter(|r| is_checked(r, overrides)).map(|r| r.id.clone()).collect()
}

/// `checkLine`: "3 of 4 hits checked".
pub fn check_line(rows: &[Row], overrides: &HashMap<String, bool>) -> String {
    let total = rows.iter().filter(|r| r.can_check()).count();
    format!("{} of {total} {} checked", ticked(rows, overrides).len(), if total == 1 { "hit" } else { "hits" })
}

/// `keepTicks`: after a re-plan, the ticks of the hits the new review still has.
pub fn keep_ticks(overrides: &HashMap<String, bool>, rows: &[Row]) -> HashMap<String, bool> {
    overrides.iter().filter(|(id, _)| rows.iter().any(|r| &r.id == *id)).map(|(k, v)| (k.clone(), *v)).collect()
}

/// `timeText`: mm:ss.mmm.
pub fn time_text(ms: f64) -> String {
    let whole = ms.floor().max(0.0) as u64;
    format!("{:02}:{:02}.{:03}", whole / 60000, (whole / 1000) % 60, whole % 1000)
}

/// `laneLabel`: a lane as its header reads, its name and number; hidden lanes have no number.
pub fn lane_label(name: &str, number: Option<usize>, hidden: bool) -> String {
    match number {
        Some(n) => format!("{name} {n}"),
        None => format!("{name}{}", if hidden { " (hidden)" } else { "" }),
    }
}

/// `progressText`.
pub fn progress_text(done: usize, total: usize) -> String {
    format!("Detecting drum hits… {}%", done * 100 / total.max(1))
}

/// `listenFrom`: a second before the picked hit.
pub fn listen_from(rows: &[Row], picked: Option<&str>) -> f64 {
    rows.iter().find(|r| Some(r.id.as_str()) == picked).map_or(0.0, |r| (r.time - 1000.0).max(0.0))
}

/// `stripMarks`: each hit's place across the song, its drum and whether it is checked.
pub fn strip_marks(rows: &[Row], overrides: &HashMap<String, bool>, duration: f64) -> Vec<(f64, bool, bool)> {
    if duration <= 0.0 {
        return Vec::new();
    }
    rows.iter().map(|r| (r.time / duration, r.kick, is_checked(r, overrides))).collect()
}

/// The window's own state beside the backend's view.
#[derive(Default)]
pub struct DrumWindow {
    pub open: bool,
    for_map: Option<PathBuf>,
    overrides: HashMap<String, bool>,
    picked: Option<String>,
    /// The review the rows belong to.
    review: Option<u64>,
    started: Vec<String>,
    stem: Option<PathBuf>,
    use_stem: bool,
    /// The sensitivity being dragged; sent on release, as the Tauri slider's change is.
    sensitivity: Option<u8>,
}

fn report(app: &mut Application, result: Result<(), String>) {
    if let Err(error) = result {
        app.set_error(Some(error));
    }
}

pub fn window(ctx: &egui::Context, app: &mut Application, state: &mut DrumWindow) {
    if !state.open {
        return;
    }
    let p = &crate::theme::palette();
    let map = app.document().map(|d| d.path.clone());
    let view = app.drum_detection();
    // Another map starts over: its source, its ticks.
    if state.for_map != map {
        state.for_map = map.clone();
        state.overrides.clear();
        state.picked = None;
        state.started.clear();
        state.review = None;
        state.use_stem = matches!(view.source, Some(DrumSource::Stem(_))) || !view.has_song;
        state.stem = match &view.source {
            Some(DrumSource::Stem(path)) => Some(path.clone()),
            _ => None,
        };
    }
    // `autoStart`: the song as soon as the window opens, a stem once a file is picked; once each.
    if matches!(view.state, DrumDetectState::Idle) && !app.is_busy() && map.is_some() {
        let key = if state.use_stem { state.stem.as_ref().map(|s| s.to_string_lossy().into_owned()) } else { view.has_song.then(|| "song".to_string()) };
        if let Some(key) = key.filter(|k| !state.started.contains(k)) {
            state.started.push(key);
            let source = if state.use_stem { DrumSource::Stem(state.stem.clone().unwrap_or_default()) } else { DrumSource::Song };
            let result = app.start_drum_detection(source);
            report(app, result);
        }
    }
    let rows: Vec<Row> = match &view.state {
        DrumDetectState::Ready { rows, review, .. } => {
            let rows: Vec<Row> = rows.iter().map(Row::of).collect();
            if state.review != Some(*review) {
                state.review = Some(*review);
                state.overrides = keep_ticks(&state.overrides, &rows);
            }
            rows
        }
        _ => Vec::new(),
    };
    let numbers: HashMap<_, _> = presentation::header_numbers(app).into_iter().map(|(lane, n)| (lane.clone(), n)).collect();
    let title = format!("Detect drum hits{}", app.document().map(|d| format!(" · {}", d.title)).unwrap_or_default());
    let mut open = state.open;
    let mut options = view.options.clone();
    let mut new_options = None;
    let mut ask = None::<&str>;
    let mut spec = crate::chrome::ModalSpec::new("drum-detect", &title, 960.0);
    spec.max_height = 640.0;
    spec.body_margin = egui::Margin::same(0);
    let ready = matches!(view.state, DrumDetectState::Ready { .. });
    let checked_count = ticked(&rows, &state.overrides).len();
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            let body_h = (ui.ctx().content_rect().height() - 180.0).clamp(380.0, 580.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                // Left 300 px #151517 sidebar (1 px right #2b2b30).
                let side_resp = egui::Frame::new()
                    .fill(p.panel)
                    .inner_margin(egui::Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                        ui.set_width(272.0);
                        ui.set_min_height(body_h - 24.0);
                        ui.spacing_mut().item_spacing.y = 8.0;
                        let sec_head = |ui: &mut egui::Ui, label: &str| {
                            let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::hover());
                            ui.painter().text(egui::pos2(r.left(), r.center().y), egui::Align2::LEFT_CENTER, label, crate::theme::semibold(12.0), p.text);
                            ui.painter().line_segment([egui::pos2(r.left(), r.bottom() - 0.5), egui::pos2(r.right(), r.bottom() - 0.5)], egui::Stroke::new(1.0, p.border));
                        };
                        sec_head(ui, "Source");
                        crate::chrome::segmented_tabs(ui, &mut state.use_stem, &[(false, "Song", view.has_song), (true, "Drum stem", true)]);
                        if state.use_stem {
                            egui::Frame::new().fill(p.control).stroke(egui::Stroke::new(1.0, p.border)).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let file_label = state.stem.as_ref().and_then(|s| s.file_name()).map_or("No file yet".into(), |n| n.to_string_lossy().into_owned());
                                    ui.add(egui::Label::new(RichText::new(file_label).size(12.0).color(p.secondary)).truncate());
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.small_button(if state.stem.is_some() { "Change" } else { "Pick…" }).clicked()
                                            && let Some(file) = rfd::FileDialog::new().set_title("Pick a drum stem").add_filter("Audio", &["wav", "ogg", "mp3", "flac"]).pick_file()
                                        {
                                            state.stem = Some(file);
                                        }
                                    });
                                });
                            });
                            ui.horizontal(|ui| {
                                ui.label("Stem offset");
                                if ui.add(egui::DragValue::new(&mut options.stem_offset).speed(1.0).suffix(" ms")).changed() {
                                    new_options = Some(options.clone());
                                }
                            });
                        }
                        sec_head(ui, "Lanes");
                        for (drum, label) in [(Drum::Kick, "Kicks go to"), (Drum::Snare, "Snares go to")] {
                            let current = if drum == Drum::Kick { options.kick.clone() } else { options.snare.clone() };
                            let shown = current.as_ref().and_then(|c| view.lanes.iter().find(|l| &l.0 == c)).map_or("No lane".to_string(), |(lane, name, hidden)| lane_label(name, numbers.get(lane).copied(), *hidden));
                            ui.label(RichText::new(label).size(11.5).color(p.muted));
                            egui::ComboBox::from_id_salt(("drum-lane", label)).selected_text(shown).width(268.0).show_ui(ui, |ui| {
                                let mut pick = |ui: &mut egui::Ui, lane: Option<&dawsu_foundation::SampleIdentity>, text: String| {
                                    if ui.selectable_label(current.as_ref() == lane, text).clicked() {
                                        let mut next = options.clone();
                                        if drum == Drum::Kick { next.kick = lane.cloned() } else { next.snare = lane.cloned() }
                                        new_options = Some(next);
                                    }
                                };
                                pick(ui, None, "No lane".into());
                                for (lane, name, hidden) in &view.lanes {
                                    pick(ui, Some(lane), lane_label(name, numbers.get(lane).copied(), *hidden));
                                }
                            });
                        }
                        sec_head(ui, "Detection");
                        ui.horizontal(|ui| {
                            ui.label("Sensitivity");
                            let mut s = state.sensitivity.unwrap_or(options.sensitivity);
                            let slider = ui.add(egui::Slider::new(&mut s, 0..=100));
                            if slider.changed() {
                                state.sensitivity = Some(s);
                            }
                            if (slider.drag_stopped() || (slider.changed() && !slider.dragged())) && s != view.options.sensitivity {
                                let mut next = options.clone();
                                next.sensitivity = s;
                                new_options = Some(next);
                                state.sensitivity = None;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Object within");
                            let mut ms = options.object_ms;
                            if ui.add(egui::DragValue::new(&mut ms).range(0.0..=MAX_OBJECT_MS).suffix(" ms")).changed() {
                                let mut next = options.clone();
                                next.object_ms = ms;
                                new_options = Some(next);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Grid");
                            let shown = options.grid.map_or(format!("Editor's (1/{})", view.editor_grid), |g| format!("1/{g}"));
                            egui::ComboBox::from_id_salt("drum-grid").selected_text(shown).width(160.0).show_ui(ui, |ui| {
                                for grid in std::iter::once(None).chain(GRIDS.iter().copied().map(Some)) {
                                    let text = grid.map_or(format!("Editor's (1/{})", view.editor_grid), |g| format!("1/{g}"));
                                    if ui.selectable_label(options.grid == grid, text).clicked() {
                                        let mut next = options.clone();
                                        next.grid = grid;
                                        new_options = Some(next);
                                    }
                                }
                            });
                        });
                        if let Some(error) = &view.error {
                            ui.label(RichText::new(error).small().color(p.error));
                        }
                        });
                    });
                let sr = side_resp.response.rect;
                ui.painter().line_segment([egui::pos2(sr.right() - 0.5, sr.top()), egui::pos2(sr.right() - 0.5, sr.bottom())], egui::Stroke::new(1.0, p.border));

                // Right flex #0e0e10 review pane + 110 px #121718 top waveform strip + 32 px hit rows.
                egui::Frame::new().fill(p.canvas).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
                    ui.vertical(|ui| {
                    let pane_w = ui.available_width().max(320.0);
                    ui.set_width(pane_w);
                    ui.set_min_height(body_h - 24.0);
                    ui.spacing_mut().item_spacing.y = 8.0;

                    match &view.state {
                        DrumDetectState::Idle => {
                            ui.add_space(40.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new("Ready to detect kick and snare hits.").color(p.secondary));
                                ui.add_space(8.0);
                                if crate::chrome::primary_button(ui, "Detect", true).clicked() {
                                    state.started.clear();
                                }
                            });
                        }
                        DrumDetectState::Running { done, total } => {
                            ui.add_space(40.0);
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(progress_text(*done, *total)).color(p.accent));
                            });
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                        }
                        DrumDetectState::Ready { counts, unhides, .. } => {
                            // 110 px #121718 strip: Snare at 32% (#e28dd1), Kick at 68% (#f1ad67).
                            let (strip, _) = ui.allocate_exact_size(egui::vec2(pane_w, 110.0), egui::Sense::hover());
                            let sp = ui.painter_at(strip);
                            sp.rect(strip, 6.0, egui::Color32::from_rgb(0x12, 0x17, 0x18), egui::Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
                            let snare_y = strip.top() + strip.height() * 0.32;
                            let kick_y = strip.top() + strip.height() * 0.68;
                            sp.hline(strip.x_range(), snare_y, egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(0xe2, 0x8d, 0xd1, 45)));
                            sp.hline(strip.x_range(), kick_y, egui::Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(0xf1, 0xad, 0x67, 45)));
                            sp.text(egui::pos2(strip.left() + 8.0, snare_y - 12.0), egui::Align2::LEFT_CENTER, "Snare", crate::theme::semibold(10.0), p.clap);
                            sp.text(egui::pos2(strip.left() + 8.0, kick_y - 12.0), egui::Align2::LEFT_CENTER, "Kick", crate::theme::semibold(10.0), p.kick);
                            for (x, kick, on) in strip_marks(&rows, &state.overrides, app.duration_ms()) {
                                let at = egui::pos2(strip.left() + 6.0 + x as f32 * (strip.width() - 12.0), if kick { kick_y } else { snare_y });
                                let colour = if on { if kick { p.kick } else { p.clap } } else { p.disabled };
                                sp.add(egui::Shape::convex_polygon(vec![at + egui::vec2(0.0, -4.0), at + egui::vec2(4.0, 0.0), at + egui::vec2(0.0, 4.0), at + egui::vec2(-4.0, 0.0)], colour, egui::Stroke::NONE));
                            }
                            // 36 px list header.
                            ui.horizontal(|ui| {
                                ui.set_height(28.0);
                                ui.label(RichText::new(check_line(&rows, &state.overrides)).size(12.0).family(crate::theme::semi_family()));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(RichText::new(format!("{} hits · {} on objects · {} loose · {} flagged", counts.added, counts.on_objects, counts.loose, counts.flagged)).size(11.0).color(p.muted));
                                });
                            });
                            if !unhides.is_empty() {
                                ui.label(RichText::new(format!("Shows hidden lanes: {}", unhides.join(", "))).small().color(p.warning));
                            }
                            egui::ScrollArea::vertical().id_salt("drum-detect-rows").max_height((body_h - 210.0).max(160.0)).auto_shrink([false, true]).show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                for row in &rows {
                                    let mut on = is_checked(row, &state.overrides);
                                    let picked = state.picked.as_deref() == Some(row.id.as_str());
                                    let row_bg = if picked { p.control } else { p.panel };
                                    egui::Frame::new().fill(row_bg).corner_radius(4).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.set_min_height(24.0);
                                        ui.horizontal(|ui| {
                                            if ui.add_enabled(row.can_check(), egui::Checkbox::without_text(&mut on)).changed() {
                                                state.overrides.insert(row.id.clone(), on);
                                            }
                                            // 8x8 rotated diamond sound icon.
                                            let (dr, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                                            let dc = dr.center();
                                            let dcol = if row.kick { p.kick } else { p.clap };
                                            ui.painter().add(egui::Shape::convex_polygon(vec![dc + egui::vec2(0.0, -4.0), dc + egui::vec2(4.0, 0.0), dc + egui::vec2(0.0, 4.0), dc + egui::vec2(-4.0, 0.0)], dcol, egui::Stroke::NONE));
                                            if ui.add(egui::Label::new(RichText::new(if row.kick { "Kick" } else { "Snare" }).size(12.0).family(crate::theme::semi_family())).sense(egui::Sense::click())).clicked() {
                                                state.picked = Some(row.id.clone());
                                            }
                                            ui.label(RichText::new(time_text(row.time)).size(11.5).monospace().color(p.secondary));
                                            ui.label(RichText::new(format!("{:.0}%", row.strength * 100.0)).size(11.5).color(p.muted));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.label(RichText::new(lands_text(row.lands)).size(11.5).color(if row.lands == "flagged" { p.warning } else { p.secondary }));
                                            });
                                        });
                                    });
                                }
                            });
                        }
                    }
                    });
                });
            });
        });
        let mut close_now = false;
        m.footer(|ui| {
            if view.listening {
                if crate::chrome::secondary_button(ui, "Stop", true).clicked() {
                    ask = Some("stop");
                }
            } else if crate::chrome::secondary_button(ui, "▶ Listen", ready && !app.is_busy()).on_hover_text("Plays from a second before the picked hit").clicked() {
                ask = Some("listen");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let apply_label = if checked_count > 0 { format!("Apply {checked_count} hits") } else { "Apply".into() };
                if crate::chrome::primary_button(ui, &apply_label, ready && checked_count > 0 && !app.is_busy()).clicked() {
                    ask = Some("apply");
                }
                if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                    close_now = true;
                }
            });
        });
        if close_now {
            m.close();
        }
    });
    state.open = open;
    // `reviewRequest`: one lane for both drums is refused and nothing is sent.
    if let Some(next) = new_options {
        if next.kick.is_some() && next.kick == next.snare {
            app.set_error(Some("Pick different lanes for kicks and snares.".into()));
        } else {
            let result = app.set_drum_options(next);
            report(app, result);
        }
    }
    let ids = ticked(&rows, &state.overrides);
    match ask {
        Some("listen") => {
            let from = listen_from(&rows, state.picked.as_deref());
            let result = app.listen_drum_detection(from, &ids);
            report(app, result);
        }
        Some("stop") => app.stop_drum_listen(),
        Some("apply") => {
            if let Some(review) = state.review {
                let result = app.apply_drum_detection(review, &ids);
                report(app, result);
            }
        }
        _ => {}
    }
    if !state.open && view.listening {
        app.stop_drum_listen();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// Recorded from the original (lib/drum.js) run in Node, 2026-11-30.
    fn cases() -> Value {
        serde_json::from_str(include_str!("cases/drum-detect.json")).unwrap()
    }

    fn leak(s: &str) -> &'static str {
        Box::leak(s.to_string().into_boxed_str())
    }

    fn rows(c: &Value) -> Vec<Row> {
        c["rows"].as_array().unwrap().iter().map(|r| Row { id: r["id"].as_str().unwrap().into(), kick: r["drum"] == "kick", time: r["time"].as_f64().unwrap(), strength: r["strength"].as_f64().unwrap(), lands: leak(r["lands"].as_str().unwrap()) }).collect()
    }

    fn overrides(v: &Value) -> HashMap<String, bool> {
        v.as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_bool().unwrap())).collect()
    }

    #[test]
    fn the_review_helpers_match_the_js() {
        let c = cases();
        let all = rows(&c);
        for x in c["lands"].as_array().unwrap() {
            assert_eq!(lands_text(x[0].as_str().unwrap()), x[1].as_str().unwrap());
        }
        for x in c["checks"].as_array().unwrap() {
            let o = overrides(&x[0]);
            let checked: Vec<bool> = all.iter().map(|r| is_checked(r, &o)).collect();
            let want: Vec<bool> = x[1].as_array().unwrap().iter().map(|b| b.as_bool().unwrap()).collect();
            assert_eq!(checked, want, "{x}");
            let ids: Vec<String> = x[2].as_array().unwrap().iter().map(|i| i.as_str().unwrap().to_string()).collect();
            assert_eq!(ticked(&all, &o), ids);
            assert_eq!(check_line(&all, &o), x[3].as_str().unwrap());
            assert_eq!(keep_ticks(&o, &all[..3]), overrides(&x[4]), "{x}");
        }
        for x in c["lines"].as_array().unwrap() {
            let picked: Vec<Row> = x[0].as_array().unwrap().iter().map(|id| all.iter().find(|r| r.id == id.as_str().unwrap()).unwrap().clone()).collect();
            assert_eq!(check_line(&picked, &HashMap::new()), x[1].as_str().unwrap());
        }
        for x in c["times"].as_array().unwrap() {
            assert_eq!(time_text(x[0].as_f64().unwrap()), x[1].as_str().unwrap());
        }
        for x in c["labels"].as_array().unwrap() {
            let l = &x[0];
            assert_eq!(lane_label(l["name"].as_str().unwrap(), l["number"].as_u64().map(|n| n as usize), l["hidden"].as_bool().unwrap_or(false)), x[1].as_str().unwrap());
        }
        for x in c["progress"].as_array().unwrap() {
            assert_eq!(progress_text(x[0].as_u64().unwrap() as usize, x[1].as_u64().unwrap() as usize), x[2].as_str().unwrap());
        }
        for x in c["listens"].as_array().unwrap() {
            assert_eq!(listen_from(&all, x[0].as_str()), x[1].as_f64().unwrap());
        }
        for x in c["strips"].as_array().unwrap() {
            let got = strip_marks(&all, &overrides(&x[1]), x[0].as_f64().unwrap());
            let want: Vec<(f64, bool, bool)> = x[2].as_array().unwrap().iter().map(|m| (m["x"].as_f64().unwrap(), m["drum"] == "kick", m["on"].as_bool().unwrap())).collect();
            assert_eq!(got, want, "{x}");
        }
    }
}
