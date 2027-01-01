//! Keysound track, note and scale controls and the chord check window.

use super::*;

/// The box of the instrument picker and the edit button beside it; only a line when it is off.
fn instrument_box(ui: &egui::Ui, button: &egui::Response) {
    if ui.is_enabled() {
        let p = crate::theme::palette();
        let fill = if button.hovered() { p.hover } else { p.control };
        ui.painter().rect(button.rect, RADIUS_SMALL, fill, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    } else {
        crate::chrome::off_edge(ui, button.rect);
    }
}

/// The Inspector in Keysounds mode (Tauri `InspectorKeysounds`): the active track, its instrument
/// slot (the piano button opens the list, the Edit icon the VST3's window), the note tools, and the
/// scale. Uses `inspector::collapsing` + `field_row` + `static_grip` so it matches `Selection`/`Lane`.
/// The chord alert banner and Generate CTA live in [`inspector_footer`], pinned at the Inspector's bottom.
pub fn inspector(ui: &mut egui::Ui, app: &mut Application, roll: &mut Roll, snap_on: bool) {
    let p = &crate::theme::palette();
    let Some(summary) = roll.summary.clone() else { return };
    performance::panel(ui, app, roll, &summary);
    let mut asks = Vec::new();
    let top = ui.cursor().top();
    crate::inspector::collapsing(ui, "Keysounds", true, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        track_controls(ui, app, roll, &summary, p, &mut asks);
        note_controls(ui, &summary, p, snap_on, &mut asks);
        scale_controls(ui, roll, p);

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if crate::inspector::button(ui, true, "Open keysound project…").clicked() {
                asks.extend(crate::keysound_files::ask_open());
            }
        });
    });
    crate::inspector::static_grip(ui, top);
    for ask in asks {
        roll.run(app, ask);
    }
}

fn track_controls(ui: &mut egui::Ui, app: &mut Application, roll: &mut Roll, summary: &Summary, p: &crate::theme::Palette, asks: &mut Vec<Ask>) {
    let track = summary.active();
    crate::inspector::field_row(ui, "Track", 30.0, |ui| {
        if summary.tracks.is_empty() {
            if crate::inspector::button(ui, true, "New track").clicked() {
                asks.push(Ask::AddTrack);
            }
        } else {
            let shown = summary
                .tracks
                .iter()
                .position(|t| Some(t.id) == summary.active_track_id)
                .map_or_else(String::new, |i| format!("{} · {}", i + 1, summary.tracks[i].name));
            let w = ui.available_width().clamp(64.0, 128.0);
            crate::controls::combo("ks-track").selected_text(shown).width(w).truncate().show_ui(ui, |ui| {
                for (i, t) in summary.tracks.iter().enumerate() {
                    if ui.selectable_label(Some(t.id) == summary.active_track_id, format!("{} · {}", i + 1, t.name)).clicked() {
                        asks.push(Ask::SelectTrack(t.id));
                    }
                }
            });
        }
    });
    if let Some(t) = track {
        crate::inspector::summary(ui, RichText::new(ks::track_caption(Some(t))).size(11.5).color(p.muted));
    }

    ui.add_space(4.0);
    crate::inspector::summary(ui, RichText::new("Track").size(11.0).color(p.muted));
    let choices_len = ribbon_instrument::instrument_choices(summary).len();
    egui::Frame::new()
        .fill(p.inspector_card_bg())
        .stroke(Stroke::new(1.0, p.inspector_card_border()))
        .corner_radius(RADIUS_SMALL)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.label(RichText::new("Instrument").size(11.0).color(p.secondary));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let loaded = track.is_some_and(|t| t.has_vst3);
                let name = ribbon_instrument::clean_instrument_name(track);
                let pick_w = (ui.available_width() - 32.0).max(72.0);
                let menu = crate::controls::enabled_ui(ui, track.is_some(), |ui| {
                    let (pr, resp) = ui.allocate_exact_size(egui::vec2(pick_w, 26.0), egui::Sense::click());
                    instrument_box(ui, &resp);
                    let ink = p.text;
                    if let Some(icon) = crate::chrome::icon(ui.ctx(), "Piano") {
                        ui.painter().image(
                            icon.id(),
                            Rect::from_center_size(Pos2::new(pr.left() + 13.0, pr.center().y), egui::vec2(15.0, 15.0)),
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            ink,
                        );
                    }
                    let mut job = egui::text::LayoutJob::simple_singleline(name.clone(), FontId::proportional(11.5), ink);
                    job.wrap = egui::text::TextWrapping::truncate_at_width((pr.width() - 36.0).max(20.0));
                    let g = ui.fonts_mut(|f| f.layout_job(job));
                    ui.painter().galley(Pos2::new(pr.left() + 24.0, pr.center().y - g.size().y / 2.0), g, ink);
                    crate::chrome::chevron(ui.painter(), Pos2::new(pr.right() - 12.0, pr.center().y), true, p.muted);
                    resp
                })
                .inner
                .on_hover_text(format!("Track instrument: {name}"));
                egui::Popup::menu(&menu).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
                    crate::theme::menu(ui);
                    ribbon_instrument::show_instrument_picker_menu(ui, app, roll, summary, track, "track-instruments", asks);
                });
                let edit_resp = crate::controls::enabled_ui(ui, loaded, |ui| {
                    let (er, resp) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), egui::Sense::click());
                    instrument_box(ui, &resp);
                    if let Some(t) = crate::chrome::icon(ui.ctx(), "EditInstrument") {
                        ui.painter().image(
                            t.id(),
                            Rect::from_center_size(er.center(), egui::vec2(15.0, 15.0)),
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                            p.text,
                        );
                    }
                    resp
                })
                .inner
                .on_hover_text(if loaded { "Open the instrument's window" } else { "Load a VST3 instrument first" });
                if edit_resp.clicked()
                    && let Some(t) = track
                {
                    asks.push(Ask::Send(json!({ "kind": "open_editor", "trackId": t.id })));
                }
            });
        });
    if let Some(t) = track.filter(|t| t.is_soundfont && t.soundfont_presets.len() > 1) {
        crate::inspector::field_row(ui, "Preset", 30.0, |ui| {
            let shown = t.soundfont_presets.get(t.soundfont_preset).cloned().unwrap_or_default();
            let w = ui.available_width().clamp(64.0, 128.0);
            crate::controls::combo("ks-sf-preset").selected_text(shown).width(w).truncate().show_ui(ui, |ui| {
                let query =
                    if t.soundfont_presets.len() > 6 { crate::list_filter::chip(ui, "ks-sf-preset-filter", "Type to filter…") } else { String::new() };
                let matches = crate::list_filter::filter_indices(&t.soundfont_presets, &query, Clone::clone);
                if matches.is_empty() {
                    crate::list_filter::empty_notice(ui, &query);
                }
                for i in matches {
                    let preset = &t.soundfont_presets[i];
                    if ui.selectable_label(i == t.soundfont_preset, preset).clicked() && i != t.soundfont_preset {
                        asks.push(Ask::Send(json!({ "kind": "set_soundfont_preset", "trackId": t.id, "presetIndex": i })));
                    }
                }
            });
        });
    }
    // Imported sustain pedal: on by default; off lets every note stop at its own end.
    roll.sustain_off = track.and_then(|t| app.keysound_sustain_pedal(t.id)) == Some(false);
    if let Some(t) = track.filter(|_| !roll.sustain.is_empty()) {
        let mut on = !roll.sustain_off;
        if crate::chrome::switch_row(ui, &mut on, "Use sustain pedal", true)
            .on_hover_text("Off: each note stops at its own end in playback and the bounce")
            .changed()
        {
            // Refresh the summary so the unsaved dot and Edit > Undo update at once.
            match app.set_keysound_sustain_pedal(t.id, on) {
                Ok(()) => roll.refresh(app),
                Err(error) => app.set_error(Some(format!("Sustain pedal: {error}"))),
            }
        }
    }
    let delete = RichText::new("Delete track").size(12.0).color(p.error);
    let delete = egui::Button::new(delete).corner_radius(RADIUS_SMALL).min_size(egui::vec2(0.0, 26.0));
    if let Some(t) = track
        && ui.add(delete).clicked()
    {
        asks.push(Ask::Send(json!({ "kind": "delete_track", "trackId": t.id })));
    }
    let (status, tone) = ks::keysounds_status(summary, track, choices_len);
    if !status.is_empty() {
        crate::inspector::summary(
            ui,
            RichText::new(status).size(11.5).color(match tone {
                "ready" => p.accent_text(),
                "warning" => p.warning,
                _ => p.secondary,
            }),
        );
    }
}

fn note_controls(ui: &mut egui::Ui, summary: &Summary, p: &crate::theme::Palette, snap_on: bool, asks: &mut Vec<Ask>) {
    let track = summary.active();
    ui.add_space(4.0);
    crate::inspector::summary(ui, RichText::new("Notes").size(11.0).color(p.muted));
    let notes = track.map_or(0, |t| t.notes.len());
    let id = track.map(|t| t.id);
    ui.horizontal_wrapped(|ui| {
        let mut tool = |ui: &mut egui::Ui, enabled: bool, label: &str, hint: &str, payload: Value| {
            if crate::inspector::button(ui, enabled, label).on_hover_text(hint).clicked() {
                asks.push(Ask::Send(payload));
            }
        };
        tool(
            ui,
            notes > 0 && snap_on,
            "Snap to grid",
            if snap_on { "Snap every note start to the editor's snap" } else { "Turn Snap on to snap notes to the grid" },
            json!({ "kind": "snap_notes_to_grid", "trackId": id }),
        );
        tool(ui, notes > 0, "Trim overlaps", "Trim each note where the next one starts", json!({ "kind": "trim_overlaps", "trackId": id }));
        tool(
            ui,
            notes >= 2,
            "Strum",
            "Strum simultaneous chord notes (+20 ms per voice)",
            json!({ "kind": "strum_notes", "trackId": id, "spreadMs": 20, "direction": "up", "chordToleranceMs": 15 }),
        );
        tool(
            ui,
            notes > 0,
            "Humanize",
            "Subtly humanize timing (±10 ms) and velocity (±12)",
            json!({ "kind": "humanise_notes", "trackId": id, "timingMs": 10, "velocityRange": 12 }),
        );
        tool(
            ui,
            notes > 0,
            "Sync to objects",
            "Move each note onto the nearest hit object (50 ms at most)",
            json!({ "kind": "sync_to_objects", "trackId": id, "maxShiftMs": 50 }),
        );
    });
    egui::Frame::new()
        .fill(p.inspector_card_bg())
        .stroke(Stroke::new(1.0, p.inspector_card_border()))
        .corner_radius(RADIUS_SMALL)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.label(RichText::new("Transpose").size(11.0).color(p.secondary));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let btn_w = ((ui.available_width() - 12.0) / 4.0).max(26.0);
                for (label, semitones) in [("−12", -12), ("−1", -1), ("+1", 1), ("+12", 12)] {
                    if crate::controls::add_enabled(
                        ui,
                        notes > 0,
                        egui::Button::new(RichText::new(label).size(11.0)).corner_radius(RADIUS_SMALL).min_size(egui::vec2(btn_w, 24.0)),
                    )
                    .clicked()
                    {
                        asks.push(Ask::Send(json!({ "kind": "transpose_notes", "trackId": id, "semitones": semitones })));
                    }
                }
            });
        });
    if let Some(sync) = &summary.sync_result {
        let synced = sync["syncedCount"].as_u64().unwrap_or(0);
        let unsynced = sync["unsyncedCount"].as_u64().unwrap_or(0);
        let tail = if unsynced > 0 { format!(" ({unsynced} not near an object).") } else { ".".into() };
        crate::inspector::summary(
            ui,
            RichText::new(format!("Synced to beatmap objects: {synced} {}{tail}", if synced == 1 { "note" } else { "notes" }))
                .size(11.5)
                .color(p.accent_text()),
        );
    }
}

fn scale_controls(ui: &mut egui::Ui, roll: &mut Roll, p: &crate::theme::Palette) {
    ui.add_space(4.0);
    crate::inspector::summary(ui, RichText::new("Scale").size(11.0).color(p.muted));
    crate::inspector::field_row(ui, "Root", 30.0, |ui| {
        crate::controls::combo("ks-root").selected_text(ks::NAMES[usize::from(roll.scale_root % 12)]).width(68.0).show_ui(ui, |ui| {
            for (root, name) in ks::NAMES.iter().enumerate() {
                if ui.selectable_label(usize::from(roll.scale_root) == root, *name).clicked() {
                    roll.set_scale_root_pitch_class(root as u8);
                }
            }
        });
    });
    crate::inspector::field_row(ui, "Scale", 30.0, |ui| {
        let label = roll.scale_display_name();
        let w = ui.available_width().clamp(64.0, 128.0);
        crate::controls::combo("ks-scale").selected_text(label).width(w).truncate().show_ui(ui, |ui| {
            let query = if ks::SCALES.len() > 6 { crate::list_filter::chip(ui, "ks-scale-filter", "Type to filter scales…") } else { String::new() };
            let matches = crate::list_filter::filter_indices(ks::SCALES.as_slice(), &query, |entry| entry.1.to_string());
            if matches.is_empty() {
                crate::list_filter::empty_notice(ui, &query);
            }
            for idx in matches {
                let &(id, name, _) = &ks::SCALES[idx];
                if ui.selectable_label(roll.custom_scale_mask.is_none() && roll.scale == id, name).clicked() {
                    roll.scale = id;
                    roll.custom_scale_mask = None;
                    if id == "chromatic" {
                        roll.fold = false;
                    }
                }
            }
        });
    });
    let chromatic = roll.is_chromatic_scale();
    crate::inspector::field_row(ui, "Fold rows to scale", 28.0, |ui| {
        crate::controls::enabled_ui(ui, !chromatic, |ui| {
            if crate::chrome::switch(ui, roll.fold && !chromatic).clicked() {
                roll.fold = !roll.fold;
            }
        });
    });
}

/// Tauri's Synced to beatmap objects body: how many notes moved onto an object, and how many had none.
pub fn sync_text(result: &Value) -> String {
    let synced = result["syncedCount"].as_u64().unwrap_or(0);
    let unsynced = result["unsyncedCount"].as_u64().unwrap_or(0);
    format!(
        "{synced} {} synced{}",
        if synced == 1 { "note" } else { "notes" },
        if unsynced > 0 { format!(" ({unsynced} not near an object).") } else { ".".into() }
    )
}

/// Non-blocking timing/duplicate-pitch check list popover (polyphonic chords auto-flatten on Generate).
pub fn chord_window(ctx: &egui::Context, app: &mut Application, roll: &mut Roll) {
    if let Some(summary) = roll.summary.as_ref() {
        roll.checks.update(app, summary.revision);
    }
    if !roll.chords_open || roll.checks.rows.is_empty() {
        roll.chords_open = false;
        return;
    }
    let p = crate::theme::palette();
    let rows = roll.checks.rows.clone();
    let mut open = true;
    let mut jump = None;
    let frame = crate::theme::surface().inner_margin(14);
    egui::Window::new("Things to check")
        .id(egui::Id::unique("ks-chord-resolver"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .fixed_size(egui::vec2(340.0, 0.0))
        .frame(frame)
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.horizontal(|ui| {
                ui.label(RichText::new(chord_check::heading(rows.len())).size(13.5).family(crate::theme::semi_family()).color(p.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if crate::chrome::close_button(ui).clicked() {
                        open = false;
                    }
                });
            });
            jump = chord_check::list(ui, &rows);
        });
    if let Some(row) = jump {
        chord_check::jump(roll, app, &row);
    }
    if !open {
        roll.chords_open = false;
    }
}
