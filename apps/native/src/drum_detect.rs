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
    egui::Window::new(title).id(egui::Id::unique("drum-detect")).open(&mut open).default_width(640.0).default_height(560.0).show(ctx, |ui| {
        ui.label(RichText::new("Source").strong());
        ui.horizontal(|ui| {
            if ui.add_enabled(view.has_song, egui::Button::selectable(!state.use_stem, "Song")).clicked() {
                state.use_stem = false;
            }
            if ui.add(egui::Button::selectable(state.use_stem, "Drum stem")).clicked() {
                state.use_stem = true;
            }
            if state.use_stem {
                ui.label(state.stem.as_ref().and_then(|s| s.file_name()).map_or("No file yet".into(), |n| n.to_string_lossy().into_owned()));
                if ui.small_button(if state.stem.is_some() { "Change" } else { "Pick a file…" }).clicked()
                    && let Some(file) = rfd::FileDialog::new().set_title("Pick a drum stem").add_filter("Audio", &["wav", "ogg", "mp3", "flac"]).pick_file()
                {
                    state.stem = Some(file);
                }
            }
        });
        if state.use_stem {
            ui.horizontal(|ui| {
                ui.label("Stem offset");
                if ui.add(egui::DragValue::new(&mut options.stem_offset).speed(1.0).suffix(" ms")).changed() {
                    new_options = Some(options.clone());
                }
            });
        }
        ui.separator();
        ui.label(RichText::new("Lanes").strong());
        for (drum, label) in [(Drum::Kick, "Kicks go to"), (Drum::Snare, "Snares go to")] {
            let current = if drum == Drum::Kick { options.kick.clone() } else { options.snare.clone() };
            let shown = current.as_ref().and_then(|c| view.lanes.iter().find(|l| &l.0 == c)).map_or("No lane".to_string(), |(lane, name, hidden)| lane_label(name, numbers.get(lane).copied(), *hidden));
            ui.horizontal(|ui| {
                ui.label(label);
                egui::ComboBox::from_id_salt(("drum-lane", label)).selected_text(shown).width(260.0).show_ui(ui, |ui| {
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
            });
        }
        ui.separator();
        ui.label(RichText::new("Detection").strong());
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
            ui.label("Grid");
            let shown = options.grid.map_or(format!("Editor's (1/{})", view.editor_grid), |g| format!("1/{g}"));
            egui::ComboBox::from_id_salt("drum-grid").selected_text(shown).show_ui(ui, |ui| {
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
        ui.separator();
        if let Some(error) = &view.error {
            ui.label(RichText::new(error).color(p.error));
        }
        match &view.state {
            DrumDetectState::Idle => {
                if ui.button("Detect").clicked() {
                    state.started.clear();
                }
            }
            DrumDetectState::Running { done, total } => {
                ui.label(progress_text(*done, *total));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
            DrumDetectState::Ready { counts, unhides, .. } => {
                ui.label(format!("{} hits: {} on objects, {} loose, {} flagged, {} already there", counts.added, counts.on_objects, counts.loose, counts.flagged, counts.duplicates));
                if !unhides.is_empty() {
                    ui.label(RichText::new(format!("Shows hidden lanes: {}", unhides.join(", "))).small().color(p.warning));
                }
                // The strip: every hit across the song, kicks above, snares below.
                let (strip, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 24.0), egui::Sense::hover());
                ui.painter().rect_filled(strip, 3.0, p.control);
                for (x, kick, on) in strip_marks(&rows, &state.overrides, app.duration_ms()) {
                    let at = egui::pos2(strip.left() + x as f32 * strip.width(), if kick { strip.top() + 7.0 } else { strip.bottom() - 7.0 });
                    let colour = if on { if kick { p.accent } else { p.warning } } else { p.muted };
                    ui.painter().add(egui::Shape::convex_polygon(vec![at + egui::vec2(0.0, -4.0), at + egui::vec2(4.0, 0.0), at + egui::vec2(0.0, 4.0), at + egui::vec2(-4.0, 0.0)], colour, egui::Stroke::NONE));
                }
                ui.label(check_line(&rows, &state.overrides));
                egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    egui::Grid::new("drum-rows").striped(true).num_columns(5).show(ui, |ui| {
                        for row in &rows {
                            let mut on = is_checked(row, &state.overrides);
                            if ui.add_enabled(row.can_check(), egui::Checkbox::without_text(&mut on)).changed() {
                                state.overrides.insert(row.id.clone(), on);
                            }
                            let picked = state.picked.as_deref() == Some(row.id.as_str());
                            if ui.selectable_label(picked, if row.kick { "Kick" } else { "Snare" }).clicked() {
                                state.picked = Some(row.id.clone());
                            }
                            ui.label(RichText::new(time_text(row.time)).monospace());
                            ui.label(format!("{:.0}%", row.strength * 100.0));
                            ui.label(RichText::new(lands_text(row.lands)).color(if row.lands == "flagged" { p.warning } else { p.secondary }));
                            ui.end_row();
                        }
                    });
                });
            }
        }
        ui.horizontal(|ui| {
            let ready = matches!(view.state, DrumDetectState::Ready { .. });
            if view.listening {
                if ui.button("Stop").clicked() {
                    ask = Some("stop");
                }
            } else if ui.add_enabled(ready && !app.is_busy(), egui::Button::new("▶ Listen")).on_hover_text("Plays from a second before the picked hit").clicked() {
                ask = Some("listen");
            }
            let checked = ticked(&rows, &state.overrides).len();
            if ui.add_enabled(ready && checked > 0 && !app.is_busy(), egui::Button::new(RichText::new("Apply").strong())).clicked() {
                ask = Some("apply");
            }
        });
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
