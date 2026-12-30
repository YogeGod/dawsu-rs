use super::*;
mod diagram;

#[derive(Default)]
pub(crate) struct Panel {
    open: bool,
    references: Option<(u64, usize, Value)>,
    awaiting: bool,
    pub(crate) peaks: Vec<f32>,
    drag: Option<(f64, bool, u64, u64, Option<u64>)>,
    identity: (u64, u64, Vec<usize>),
    generation: Option<u64>,
    source: Option<String>,
    mapping: Vec<usize>,
    strum_key: usize,
    target: usize,
    pitch: Option<u8>,
    chord: Vec<u8>,
}

const BAND: f32 = 27.;
pub(super) fn draw_style(ui: &egui::Ui, r: &mut Roll, f: &Frame, hovered: bool, asks: &mut Vec<Ask>) -> bool {
    let Some(summary) = r.summary.as_ref() else { return false };
    let Some(t) = summary.active() else { return false };
    if !r.performance.open || summary.performance["styleSupport"] != true || r.drag.is_some() {
        r.performance.drag = None;
        return false;
    }
    let (pos, start, erase, down) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.primary_pressed(), i.pointer.secondary_pressed(), i.pointer.any_down()));
    let over = hovered && pos.is_some_and(|p| f.area.contains(p) && p.y < f.area.top() + BAND);
    let at = pos.map(|p| f.start_ms + f64::from(p.x - f.area.left()) * f.ms_per_px);
    if over
        && (start || erase)
        && let Some(ms) = at
    {
        r.performance.drag = Some((ms, !erase, t.id, summary.revision, summary.performance["generation"].as_u64()));
    }
    let Some((from, pluck, id, rev, generation)) = r.performance.drag else { return over };
    if !down {
        r.performance.drag = None;
        if let Some(to) = at
            && t.id == id
            && summary.revision == rev
            && generation == summary.performance["generation"].as_u64()
        {
            let nearest = |ms: f64| t.notes.iter().min_by(|a, b| (a.start_ms - ms).abs().total_cmp(&(b.start_ms - ms).abs())).map(|n| n.index);
            if let (Some(a), Some(b)) = (nearest(from), nearest(to)) {
                asks.push(Ask::Send(
                    json!({"kind":"performance","action":"style","trackId":id,"indices":[a,b],"pluck":pluck,"revision":rev,"generation":generation}),
                ));
            }
        }
    }
    true
}
fn plucked(s: &Summary, ms: f64) -> bool {
    s.performance["styles"]
        .as_array()
        .is_some_and(|spans| spans.iter().any(|span| span["start_ms"].as_f64().is_some_and(|a| ms >= a) && span["end_ms"].as_f64().is_some_and(|b| ms < b)))
}

fn key_color(key: usize) -> Color32 {
    let p = crate::theme::palette();
    [p.teal, p.accent, p.kick, p.hat, p.clap, p.percussion][key.saturating_sub(1) % 6]
}
pub(super) fn note_ink(r: &Roll, n: &Note) -> Option<(Color32, String)> {
    let s = r.summary.as_ref()?;
    if !r.performance.open {
        return None;
    }
    let name = ks::pitch_name(n.pitch);
    let p = crate::theme::palette();
    if s.performance["styles"].as_array().is_some_and(|a| !a.is_empty()) {
        return Some(if plucked(s, n.start_ms) { (p.warning, format!("{name}  Piz")) } else { (p.accent, format!("{name}  Bow")) });
    }
    let voice = s.performance["voices"].get(n.index)?;
    let key = voice[0].as_u64()? as usize;
    if voice[2] == true {
        let blend = f32::from(n.velocity) / 127.;
        return Some((p.hat.lerp_to_gamma(p.teal, blend), format!("{name}   +{:.0} ms   /   {}", voice[1].as_f64()?, n.velocity)));
    }
    Some((key_color(key), format!("{name}   Key {key}")))
}

pub(super) fn lane(p: &egui::Painter, r: &Roll, f: &Frame) {
    let Some(s) = r.summary.as_ref() else { return };
    let Some(t) = s.active() else { return };
    if !r.performance.open {
        return;
    }
    let palette = crate::theme::palette();
    let painter = p.with_clip_rect(f.area);
    let x = |ms: f64| f.area.left() + ((ms - f.start_ms) / f.ms_per_px) as f32;
    let band = Rect::from_min_size(f.area.min, egui::vec2(f.area.width(), BAND));
    painter.rect_filled(band, 0., palette.canvas);
    let styles = s.performance["styles"].as_array().is_some_and(|a| !a.is_empty());
    let assigned = s.performance["groups"].as_array().is_some_and(|a| !a.is_empty());
    if !styles && assigned {
        let mut cursor = band.left() + 10.;
        for g in s.performance["groups"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|g| g["notes"].as_array().is_some_and(|a| a.iter().any(|n| n[3].as_u64().is_some_and(|i| r.is_selected(i as usize)))))
        {
            let key = g["x"].as_u64().unwrap_or_default() as usize;
            let color = key_color(key);
            let pitches = g["notes"]
                .as_array()
                .into_iter()
                .flatten()
                .take(8)
                .map(|row| ks::pitch_name(row[0].as_u64().unwrap_or_default() as u8))
                .collect::<Vec<_>>()
                .join("   ");
            painter.circle_filled(egui::pos2(cursor, band.center().y), 4., color);
            let label = painter.text(
                egui::pos2(cursor + 10., band.center().y),
                Align2::LEFT_CENTER,
                format!("Key {key}     {pitches}"),
                crate::theme::semibold(12.),
                color,
            );
            cursor = label.right() + 26.;
        }
        return;
    }
    let first = t.notes.partition_point(|n| n.start_ms < f.start_ms).saturating_sub(1);
    for (i, n) in t.notes.iter().enumerate().skip(first) {
        let left = x(n.start_ms);
        if left > band.right() {
            break;
        }
        let end = t.notes.get(i + 1).map_or(n.end_ms, |next| next.start_ms);
        let right = x(end);
        if right <= left {
            continue;
        }
        let pizz = plucked(s, n.start_ms);
        let ink = if pizz { palette.warning } else { palette.accent };
        let cell = Rect::from_min_max(egui::pos2(left, band.top() + 1.), egui::pos2((right - 1.).max(left), band.bottom() - 1.));
        painter.rect_filled(cell, crate::theme::RADIUS_MARK, palette.panel.lerp_to_gamma(ink, 0.17));
        if cell.width() > 31. {
            let style = if pizz { "Piz" } else { "Bow" };
            let text = if cell.width() > 60. { format!("{}   {style}", i + 1) } else { style.into() };
            painter.text(cell.center(), Align2::CENTER_CENTER, text, crate::theme::semibold(11.), ink);
        }
        if n.start_ms <= f.playhead_ms && f.playhead_ms < end {
            painter.line_segment([cell.left_bottom(), cell.right_bottom()], Stroke::new(2., palette.clap));
        }
    }
}
pub(super) fn panel(ui: &mut egui::Ui, app: &mut Application, roll: &mut Roll, s: &Summary) {
    let Some(track) = s.active() else { return };
    let data = &s.performance;
    if let Some(w) = data["warning"].as_str() {
        ui.colored_label(ui.visuals().warn_fg_color, w);
    }
    if ui.selectable_label(roll.performance.open, RichText::new("Key assignments & styles").strong().color(crate::theme::palette().accent)).clicked() {
        roll.performance.open ^= true;
    }
    if !roll.performance.open {
        return;
    }
    ui.add_space(4.);
    let mut reference_change = None;
    let title = data["reference"].as_str().map(|name| {
        let version = name.rsplit_once('[').and_then(|(_, part)| part.strip_suffix("].osu")).unwrap_or(name);
        let size = format!("{}K", data["columns"]);
        if version.eq_ignore_ascii_case(&size) { format!("Mania  \u{b7}  {size}") } else { format!("Mania  \u{b7}  {size}  \u{b7}  {version}") }
    });
    let picker = crate::controls::combo("keysound-reference")
        .width(ui.available_width().min(210.))
        .truncate()
        .selected_text(title.as_deref().unwrap_or("Choose mania reference"))
        .show_ui(ui, |ui| {
            if ui.selectable_label(data["reference"].is_null(), "Use open difficulty").clicked() {
                reference_change = Some(json!({"kind":"clear_reference"}));
            }
            let generation = app.document_generation();
            let count = app.document().map_or(0, |d| d.difficulties.len());
            let cache = &mut roll.performance.references;
            if cache.as_ref().is_some_and(|(g, n, _)| (*g, *n) != (generation, count)) {
                *cache = None;
                let _ = app.keysounds_action(&json!({"kind":"list_references","cancel":true}));
            }
            let (_, _, result) = cache.get_or_insert((generation, count, Value::Null));
            if result.is_null() {
                *result = app.keysounds_action(&json!({"kind":"list_references"})).unwrap_or_else(Value::String);
            }
            if result.is_null() {
                ui.label("Checking difficulties…");
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(16));
            } else if let Some(error) = result.as_str() {
                ui.label(error);
            } else if let Some(rows) = result.as_array() {
                if rows.is_empty() {
                    ui.label("No mania difficulties for this song.");
                }
                for row in rows {
                    let Some(name) = row["name"].as_str() else { continue };
                    let size = format!("{}K", row["columns"]);
                    let version = row["version"].as_str().unwrap_or(name);
                    let label = if version.eq_ignore_ascii_case(&size) { size } else { format!("{size} · {version}") };
                    if ui.selectable_label(data["reference"] == name, label).on_hover_text(name).clicked() {
                        reference_change = Some(json!({"kind":"choose_reference","name":name}));
                    }
                }
            }
        });
    if picker.inner.is_none()
        && let Some((_, _, Value::Null)) = roll.performance.references.take()
    {
        let _ = app.keysounds_action(&json!({"kind":"list_references","cancel":true}));
    }
    if let Some(name) = data["reference"].as_str() {
        picker.response.on_hover_text(name);
    }
    if let Some(cmd) = reference_change {
        roll.send(app, cmd);
        return;
    }
    let indices = roll.selected_note_indices();
    let notes = indices.iter().filter_map(|&i| track.notes.get(i)).collect::<Vec<_>>();
    let mut command = None;
    let state = &mut roll.performance;
    let id = track.id;
    let generation = data["generation"].as_u64();
    let source = data["reference"].as_str();
    if state.generation != generation || state.source.as_deref() != source || state.identity.0 != id {
        state.generation = generation;
        state.source = source.map(str::to_owned);
        state.target = 0;
        state.chord.clear();
        state.drag = None;
        state.mapping.clear();
        state.awaiting = false;
        state.peaks.clear();
    }
    let identity = (id, s.revision, indices.clone());
    if state.identity != identity {
        state.identity = identity;
        state.mapping.clear();
        state.peaks.clear();
        state.awaiting = false;
    }
    if state.awaiting {
        match app.keysounds_action(&json!({"kind":"poll_key_waveform"})) {
            Ok(Value::Null) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(25)),
            Ok(wave) => {
                state.awaiting = false;
                state.peaks = serde_json::from_value(wave).unwrap_or_default();
            }
            Err(why) => {
                state.awaiting = false;
                app.set_error(Some(why));
            }
        }
    }
    let keys = data["keys"].as_array().map(Vec::as_slice).unwrap_or_default();
    let groups = data["groups"].as_array().map(Vec::as_slice).unwrap_or_default();
    let supported = data["supported"] == true;
    if !supported {
        ui.label("Assignments need the built-in synth, SF2 or SFZ.");
    }
    if data["styleSupport"] != true {
        ui.label("Playing styles need the built-in synth.");
    }
    let time = |k: &Value| k[1].as_f64().unwrap_or_default();
    let index = |k: &Value| k[0].as_u64().unwrap_or_default() as usize;
    let x = |k: &Value| k[2].as_i64().unwrap_or_default();
    crate::controls::enabled_ui(ui, supported, |ui| {
        if !notes.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (label, pluck) in [("Pizzicato", true), ("Bowed", false)] {
                    if crate::controls::add_enabled(ui, data["styleSupport"] == true, egui::Button::new(label)).clicked() {
                        command = Some(json!({"action":"style","pluck":pluck}));
                    }
                }
                if ui.button("Hear key").clicked() {
                    command = Some(json!({"kind":"hear_performance"}));
                }
            });
            let anchor = notes.iter().map(|n| n.start_ms).fold(f64::INFINITY, f64::min);
            let point = keys.partition_point(|k| time(k) < anchor);
            let near =
                keys[point.saturating_sub(1)..(point + 1).min(keys.len())].iter().min_by(|a, b| (time(a) - anchor).abs().total_cmp(&(time(b) - anchor).abs()));
            if let Some(k) = near.filter(|k| (time(k) - anchor).abs() <= 100.) {
                let at = time(k);
                let choices = &keys[keys.partition_point(|k| time(k) < at)..keys.partition_point(|k| time(k) <= at)];
                if state.mapping.len() != indices.len() {
                    state.strum_key = indices.iter().find_map(|&note| choices.iter().position(|k| k[0] == data["voices"][note][3])).unwrap_or(0);
                    state.mapping = indices
                        .iter()
                        .enumerate()
                        .map(|(i, &note)| {
                            let assigned = &data["voices"][note][3];
                            choices.iter().position(|k| k[0] == *assigned).unwrap_or(i * choices.len() / indices.len())
                        })
                        .collect();
                }
                let span = notes.iter().map(|n| n.start_ms - anchor).fold(0., f64::max);
                let styled = data["styleSupport"] == true && data["styles"].as_array().is_some_and(|spans| !spans.is_empty());
                if styled || span > 350. {
                    diagram::styles(ui, s, &notes);
                } else if choices.len() > 1 && span <= 1. {
                    diagram::split(ui, &notes, choices, &mut state.mapping, data["columns"].as_u64().unwrap_or(4) as usize);
                } else if notes.len() > 1 {
                    diagram::strum(ui, &notes, anchor);
                }
                if choices.len() > 1 && (span > 1. || choices.len() > 2) {
                    egui::CollapsingHeader::new("Choose individual keys").icon(crate::controls::fold_arrow).show(ui, |ui| {
                        for (i, n) in notes.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.label(ks::pitch_name(n.pitch));
                                let c = &mut state.mapping[i];
                                *c = (*c).min(choices.len() - 1);
                                crate::controls::combo(("key", i)).width(74.).selected_text(format!("Key {}", x(&choices[*c]))).show_ui(ui, |ui| {
                                    for (j, key) in choices.iter().enumerate() {
                                        ui.selectable_value(c, j, format!("Key {}", x(key)));
                                    }
                                });
                            });
                        }
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    let can_split = choices.len() <= notes.len() && (0..choices.len()).all(|i| state.mapping.contains(&i));
                    if crate::controls::add_enabled(ui, can_split, egui::Button::new("Assign keys").fill(crate::theme::palette().selected))
                        .on_disabled_hover_text("Leave a voice on each key.")
                        .clicked()
                    {
                        command = Some(json!({"action":"assign","keys":state.mapping.iter().map(|&c|index(&choices[c])).collect::<Vec<_>>()}));
                    }
                    if choices.len() > 1 {
                        ui.end_row();
                        ui.spacing_mut().item_spacing.x = 6.;
                        let p = crate::theme::palette();
                        ui.label(RichText::new("Strum on").color(p.muted));
                        for (i, key) in choices.iter().enumerate() {
                            let col = key[2].as_u64().unwrap_or(1) as usize;
                            let ink = key_color(col);
                            let selected = state.strum_key == i;
                            let chip = egui::Button::new(RichText::new(col.to_string()).strong().color(ink))
                                .min_size(egui::vec2(26., 24.))
                                .fill(p.canvas.lerp_to_gamma(ink, if selected { 0.24 } else { 0.06 }))
                                .stroke(egui::Stroke::new(1., if selected { ink } else { p.border }));
                            let response = ui.add(chip.selected(selected)).accessible_name(format!("Key {col}"));
                            if response.on_hover_text(format!("Strum on Key {col}")).clicked() {
                                state.strum_key = i;
                            }
                        }
                    }
                    if ui.button("Keep strum").on_hover_text("Play all selected notes on this key with their original spacing.").clicked() {
                        command = Some(json!({"action":"assign","timing":true,"keys":vec![index(&choices[state.strum_key]);indices.len()]}));
                    }
                });
            } else {
                ui.label("Select notes within 100 ms of a key to assign them.");
            }
        } else if !keys.is_empty() {
            ui.label("Step entry");
            state.target = state.target.min(keys.len() - 1);
            ui.horizontal(|ui| {
                if ui.button("‹").clicked() {
                    state.target = state.target.saturating_sub(1);
                }
                let k = &keys[state.target];
                ui.label(format!("{:.0} ms · Key {}", time(k), x(k)));
                if ui.button("›").clicked() {
                    state.target = (state.target + 1).min(keys.len() - 1);
                }
            });
            ui.horizontal(|ui| {
                let pitch = state.pitch.get_or_insert(60);
                ui.add(egui::DragValue::new(pitch).range(0..=127));
                if ui.button(format!("+ {}", ks::pitch_name(*pitch))).clicked() {
                    state.chord.push(*pitch);
                }
                if ui.button("Back").clicked() {
                    state.chord.pop();
                }
            });
            ui.label(state.chord.iter().copied().map(ks::pitch_name).collect::<Vec<_>>().join("  "));
            if ui.button("Enter & advance").clicked() {
                let pitches = if state.chord.is_empty() { vec![state.pitch.unwrap_or(60)] } else { state.chord.clone() };
                command = Some(json!({"action":"step","keys":[index(&keys[state.target])],"pitches":pitches}));
            }
        }
    });
    if !state.peaks.is_empty() {
        let p = crate::theme::palette();
        let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 45.), egui::Sense::hover());
        ui.painter().rect_filled(r, crate::theme::RADIUS_SMALL, p.canvas);
        let width = r.width() / state.peaks.len() as f32;
        let scale = 20. / state.peaks.iter().copied().fold(0.001, f32::max);
        for (i, &peak) in state.peaks.iter().enumerate() {
            let c = egui::pos2(r.left() + (i as f32 + 0.5) * width, r.center().y);
            let d = egui::vec2(0., peak * scale);
            ui.painter().line_segment([c - d, c + d], Stroke::new(width.max(0.7), p.teal));
        }
    }
    let mut chords = std::collections::BTreeMap::<u64, Vec<&Value>>::new();
    for group in groups {
        if let Some(at) = group["time"].as_f64() {
            chords.entry(at.to_bits()).or_default().push(group);
        }
    }
    if !chords.is_empty() {
        egui::ScrollArea::vertical().id_salt(("assigned-keys", &indices)).max_height(225.).show(ui, |ui| {
            for (bits, keys) in chords {
                let selected = keys.iter().any(|g| {
                    g["notes"].as_array().is_some_and(|rows| rows.iter().any(|n| n[3].as_u64().is_some_and(|i| indices.binary_search(&(i as usize)).is_ok())))
                });
                if !indices.is_empty() && !selected {
                    continue;
                }
                let time = f64::from_bits(bits);
                ui.push_id(bits, |ui| {
                    ui.strong(format!("{time} ms"));
                    for group in keys {
                        if let Some(rows) = group["notes"].as_array() {
                            let label = format!("Hear key {}", group["x"]);
                            if let Some(first) = rows.first()
                                && ui.push_id(first[3].as_u64(), |ui| ui.small_button(label)).inner.clicked()
                            {
                                command = Some(json!({"kind":"hear_performance","voiceIndex":first[3]}));
                            }
                            ui.label(
                                rows.iter()
                                    .map(|r| format!("{} +{:.0}", ks::pitch_name(r[0].as_u64().unwrap_or_default() as u8), r[1].as_f64().unwrap_or_default()))
                                    .collect::<Vec<_>>()
                                    .join("   "),
                            );
                        }
                    }
                    if ui.button(format!("Reset to automatic at {time} ms")).clicked() {
                        command = Some(json!({"action":"reset","time":time}));
                    }
                });
            }
        });
    }
    if data["styles"].as_array().is_some_and(|s| !s.is_empty()) && ui.button("Erase styles").clicked() {
        command = Some(json!({"action":"clear_styles"}));
    }
    if data["edited"] == true {
        ui.separator();
        egui::CollapsingHeader::new("Original notes only").icon(crate::controls::fold_arrow).show(ui, |ui| {
            ui.label(RichText::new("Use the open map and skip assignments and styles.").color(crate::theme::palette().muted).size(11.5));
            if ui.button("Export original notes").clicked() {
                roll.export_notes(ui, app, true);
            }
        });
    }
    ui.separator();
    if let Some(mut cmd) = command {
        if cmd["kind"].is_null() {
            cmd["kind"] = json!("performance");
        }
        cmd["generation"] = data["generation"].clone();
        cmd["revision"] = json!(s.revision);
        cmd["indices"] = if cmd["voiceIndex"].is_number() { json!([cmd["voiceIndex"]]) } else { json!(indices) };
        cmd["trackId"] = json!(id);
        let step = cmd["action"] == "step";
        let hear = cmd["kind"] == "hear_performance";
        if !roll.send(app, cmd) {
            return;
        }
        if hear {
            roll.performance.awaiting = true;
            roll.performance.peaks.clear();
        }
        if step {
            roll.performance.target += 1;
            roll.performance.chord.clear();
        }
    }
}
