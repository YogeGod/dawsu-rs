//! The Inspector (MAP.md W2-2): the selection (start, volume, sample set, additions, audition,
//! duplicate, delete), the difficulty's coverage, and the bookmarks. Every change goes through the
//! same `Application` calls the Tauri Inspector's actions make.

use crate::timeline::Lanes;
use crate::transport::{clock, parse_time};
use dawsu_application::{Application, TimelineEdit, view::SceneSnapshot};
use dawsu_foundation::{Hitsound, SampleSet};
use crate::dock::Section;
use eframe::egui::{self, RichText};

/// What the Inspector holds between frames: the start time being typed.
#[derive(Default)]
pub struct Inspector {
    start: Option<String>,
    /// A custom lane colour was dragged: the layout is saved once the pointer is released.
    colour_unsaved: bool,
    /// The Coverage review's filter, which N and Shift+N step through too.
    pub coverage_filter: crate::coverage::Filter,
    /// The History position last scrolled into view.
    history_seen: Option<usize>,
    /// The sections' order and the floating ones.
    dock: crate::dock::Dock,
    /// The objects' times and the timeline's start and width (ms), for the problem strip.
    pub objects: Vec<f64>,
    /// Whether Drums mode is on: the Volume row then also gives the drum VST3's MIDI velocity.
    pub drums: bool,
    pub view: (f64, f64),
}

/// The lane colour picker (Tauri's swatches): the palette, a custom colour and Clear colour. A custom
/// colour applies live and is saved later (`unsaved`); true once a swatch or Clear is picked.
pub fn swatches(ui: &mut egui::Ui, app: &mut Application, colour_key: &str, colour: Option<&str>, unsaved: &mut bool) -> bool {
    let shown = colour.map_or_else(crate::colour::lane_grey, str::to_string);
    let mut done = false;
    egui::Grid::new(("lane-swatches", colour_key)).spacing(egui::vec2(2.0, 2.0)).min_col_width(14.0).show(ui, |ui| {
        for (i, hex) in crate::colour::palette().into_iter().enumerate() {
            let (cell, response) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::click());
            ui.painter().rect_filled(cell, 2.0, crate::colour::colour32(&hex, 255));
            if colour == Some(hex.as_str()) {
                ui.painter().rect_stroke(cell, 2.0, egui::Stroke::new(1.5, egui::Color32::WHITE), egui::StrokeKind::Inside);
            }
            if response.on_hover_text(&hex).clicked() {
                set_lane_colour(app, colour_key, Some(hex), true);
                *unsaved = false;
                done = true;
            }
            if i % 18 == 17 {
                ui.end_row();
            }
        }
    });
    ui.horizontal(|ui| {
        let mut rgb = crate::colour::colour32(&shown, 255);
        if ui.color_edit_button_srgba(&mut rgb).changed() {
            set_lane_colour(app, colour_key, Some(format!("#{:02x}{:02x}{:02x}", rgb.r(), rgb.g(), rgb.b())), false);
            *unsaved = true;
        }
        ui.label("Custom colour");
    });
    if colour.is_some() && ui.button("Clear colour").clicked() {
        set_lane_colour(app, colour_key, None, true);
        *unsaved = false;
        done = true;
    }
    done
}

/// Gives the lane with layout key `colour_key` a colour (or none) and, with `persist`, saves the
/// layout with the session, as the Tauri lane colour dialog does (`set_lane_layout`, `save_session`).
pub fn set_lane_colour(app: &mut Application, colour_key: &str, colour: Option<String>, persist: bool) {
    if colour_key.is_empty() {
        return;
    }
    let mut layout = app.document().and_then(|d| d.lane_layout().cloned()).unwrap_or_default();
    match colour {
        Some(colour) => layout.lane_colours.insert(colour_key.to_string(), colour),
        None => layout.lane_colours.remove(colour_key),
    };
    if let Err(error) = app.set_lane_layout(layout).and_then(|()| if persist { app.save_session() } else { Ok(()) }) {
        app.set_error(Some(error));
    }
}

/// The volume range of the selected hits ("60–80%", or "80%" when they agree), from the lanes.
pub fn selected_volume_range(lanes: &Lanes) -> Option<(i32, i32)> {
    let volumes = lanes.rows.iter().flat_map(|row| row.volumes.iter().zip(&row.selected).filter(|(_, s)| **s).filter_map(|(v, _)| *v));
    volumes.fold(None, |range, v| Some(range.map_or((v, v), |(lo, hi): (i32, i32)| (lo.min(v), hi.max(v)))))
}

/// The selected lanes' names ("Clap (Soft)", "Normal (Soft) +1"), as the Tauri summary shows them.
pub fn selected_sounds(lanes: &Lanes) -> String {
    let names: Vec<String> = lanes
        .rows
        .iter()
        .filter(|row| row.selected.iter().any(|s| *s))
        // Drum rows have no set: the drum's name alone.
        .map(|row| match row.set.split(" · ").next().unwrap_or(&row.set) {
            "" => row.name.clone(),
            set => format!("{} ({set})", row.name),
        })
        .collect();
    match names.as_slice() {
        [] => String::new(),
        [one] => one.clone(),
        [first, rest @ ..] => format!("{first} +{}", rest.len()),
    }
}

/// The Inspector's sections; in Keysounds mode the Keysounds section takes Selection's place.
pub fn show(ui: &mut egui::Ui, app: &mut Application, scene: Option<&SceneSnapshot>, lanes: &Lanes, state: &mut Inspector, keys: bool) {
    if state.colour_unsaved && !ui.input(|i| i.pointer.any_down()) {
        state.colour_unsaved = false;
        if let Err(error) = app.save_session() {
            app.set_error(Some(error));
        }
    }
    let Some(scene) = scene else {
        ui.label(RichText::new("Open a difficulty to start").weak());
        return;
    };
    let path = app.document().map(|d| d.path.clone());

    // The sections in the mapper's order, each with its grip; floating ones in their own windows
    // (Tauri `inspectorDock.js`).
    state.dock.begin_frame();
    for which in state.dock.docked() {
        let top = ui.cursor().top();
        section(ui, app, scene, lanes, state, keys, &path, which);
        let bottom = ui.cursor().top();
        if bottom > top {
            state.dock.grip(ui, which, top, bottom);
        }
    }
    state.dock.follow(ui);
    for (which, at) in state.dock.floating() {
        egui::Window::new(which.title())
            .id(ui.scope_id().with(("floating-section", which.id())))
            .default_pos(at)
            .collapsible(false)
            .title_bar(false)
            .resizable(false)
            .default_width(260.0)
            .show(ui.ctx(), |ui| {
                if ui.small_button("Dock").on_hover_text("Put this section back in the Inspector").clicked() {
                    state.dock.dock_back(which);
                }
                section(ui, app, scene, lanes, state, keys, &path, which);
            });
    }
}

/// A section as Tauri's Inspector draws it (`.insp-head`): a 28 px head with the chevron and the
/// title in 12 px (the dock grip sits before it), then the body while open.
pub fn collapsing(ui: &mut egui::Ui, title: &str, default_open: bool, add: impl FnOnce(&mut egui::Ui)) {
    let p = crate::theme::palette();
    let id = ui.make_persistent_id(("inspector-section", title));
    let mut open = ui.data_mut(|d| *d.get_persisted_mut_or(id, default_open));
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), egui::Sense::click());
    if let Some(t) = crate::chrome::icon(ui.ctx(), if open { "ChevronDown" } else { "ChevronRight" }) {
        let r = egui::Rect::from_center_size(egui::pos2(rect.left() + 22.0, rect.center().y), egui::vec2(12.0, 12.0));
        ui.painter().image(t.id(), r, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), p.secondary);
    }
    ui.painter().text(egui::pos2(rect.left() + 34.0, rect.center().y), egui::Align2::LEFT_CENTER, title, crate::theme::semibold(12.0), p.text);
    if response.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_persisted(id, open));
    }
    // The body flush with the head, as Tauri's rows and buttons are; text lines take `summary`'s inset.
    if open {
        add(ui);
    }
    // Tauri's rule between sections.
    ui.add_space(5.0);
    let (line, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(line, 0.0, p.border);
    ui.add_space(2.0);
}

/// Draws the matching `⠿` grip icon at the left of a fixed Inspector section header (`Map preview`,
/// `Keysounds`) so every section aligns with the docked sections' drag grips (`dock.rs`).
pub fn static_grip(ui: &egui::Ui, top: f32) {
    let grip = egui::Rect::from_min_size(egui::pos2(ui.max_rect().left(), top + 5.0), egui::vec2(14.0, 18.0));
    ui.painter().text(grip.center(), egui::Align2::CENTER_CENTER, "⠿", egui::FontId::proportional(12.0), ui.visuals().weak_text_color());
}

/// A line of Inspector text (Tauri `.insp-summary`): inset 12 px from the rows' edge.
pub fn summary(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) {
    egui::Frame::new().inner_margin(egui::Margin { left: 12, right: 0, top: 0, bottom: 0 }).show(ui, |ui| ui.label(text));
}

/// One of Tauri's Inspector rows (`.insp-row`): the chrome colour, 4 px corners, a 12 px label at
/// the left and the control at the right.
pub fn field_row(ui: &mut egui::Ui, label: &str, height: f32, control: impl FnOnce(&mut egui::Ui)) {
    let p = crate::theme::palette();
    egui::Frame::new().fill(p.chrome).corner_radius(4).inner_margin(egui::Margin::symmetric(12, 0)).show(ui, |ui| {
        ui.set_height(height);
        ui.horizontal_centered(|ui| {
            ui.label(RichText::new(label).size(12.0).color(p.secondary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
        });
    });
}

/// A 26 px Inspector button (Tauri's control-coloured buttons).
pub fn button(ui: &mut egui::Ui, enabled: bool, text: &str) -> egui::Response {
    ui.add_enabled(enabled, egui::Button::new(RichText::new(text).size(12.0)).fill(crate::theme::palette().control).corner_radius(4).min_size(egui::vec2(0.0, 26.0)))
}

/// One Inspector section.
#[expect(clippy::too_many_arguments, reason = "the Inspector's state, each owned elsewhere")]
fn section(ui: &mut egui::Ui, app: &mut Application, scene: &SceneSnapshot, lanes: &Lanes, state: &mut Inspector, keys: bool, path: &Option<std::path::PathBuf>, which: Section) {
    match which {
    Section::Selection => if !keys {
    collapsing(ui, "Selection", true, |ui| {
        let Some(selection) = scene.selection.as_ref().filter(|s| s.count > 0) else {
            // Tauri's empty selection: the note, Edit range… and Scale by volume…, the insert volume,
            // and the Protect normals and Audition switches.
            let p = crate::theme::palette();
            ui.add_space(2.0);
            summary(ui, RichText::new("Nothing selected").size(12.0).color(p.secondary));
            ui.add_space(3.0);
            if button(ui, scene.range.is_some(), "Edit range…").on_disabled_hover_text("Mark a range with the Range tool first").clicked() {
                app.command("editRange");
            }
            if button(ui, true, "Scale by volume…").clicked() {
                app.command("scaleByVolume");
            }
            ui.add_space(1.0);
            let mut insert = scene.insert_volume;
            field_row(ui, "Insert volume", 30.0, |ui| {
                ui.label(RichText::new("%").size(11.0));
                if ui.add(egui::DragValue::new(&mut insert).range(5..=100)).changed() {
                    app.set_insert_volume(insert);
                }
            });
            for (id, label) in [("protect", "Protect normals"), ("audition", "Audition")] {
                let on = crate::menus::toggle(app, id).unwrap_or(false);
                let mut clicked = false;
                field_row(ui, label, 28.0, |ui| clicked = crate::chrome::switch(ui, on).clicked());
                if clicked {
                    crate::menus::set_toggle(app, id, !on);
                }
            }
            return;
        };
        let sounds = selected_sounds(lanes);
        let plural = if selection.count == 1 { "" } else { "s" };
        summary(ui, format!("{} hit{plural} selected{}", selection.count, if sounds.is_empty() { String::new() } else { format!(" · {sounds}") }));

        // Start: type a time and press Enter to move the selection there (as the Tauri Move button does).
        ui.horizontal(|ui| {
            ui.label("Start");
            let text = state.start.get_or_insert_with(|| clock(selection.start));
            let edit = ui.add(egui::TextEdit::singleline(text).desired_width(96.0).font(egui::TextStyle::Monospace));
            if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if let (Some(ms), Some(path)) = (parse_time(text), path.clone()) {
                    app.apply_timeline_edit(&path, TimelineEdit::MoveSelectionStart(ms));
                }
                state.start = None;
            } else if !edit.has_focus() {
                state.start = Some(clock(selection.start));
            }
        });

        // Volume: the selected hits' range; the slider sets them all, -5 and +5 move them together.
        if let Some((lo, hi)) = selected_volume_range(lanes) {
            ui.horizontal(|ui| {
                ui.label("Volume");
                let shown = if lo == hi { format!("{lo}%") } else { format!("{lo}–{hi}%") };
                ui.monospace(shown);
                if ui.small_button("−5").clicked() {
                    app.selection_volume(-5, true);
                }
                if ui.small_button("+5").clicked() {
                    app.selection_volume(5, true);
                }
                if ui.small_button("▶").on_hover_text("Audition the selection").clicked() {
                    app.audition_selection();
                }
            });
            // Drums mode adds the velocity the drum VST3 gets (Tauri `osuVolumeToMidiVelocity`, `velocityTier`),
            // on its own line so the Inspector keeps its width.
            if state.drums {
                let velocity = osu_volume_to_midi_velocity(volume_slider_value(lo, hi));
                ui.monospace(format!("Vel {velocity} ({})", velocity_tier(velocity)));
            }
            // A mixed range puts the slider at its middle (Tauri `parseVolumeDisplay`).
            let mut volume = volume_slider_value(lo, hi);
            let slider = ui.add(egui::Slider::new(&mut volume, 5..=100).suffix("%"));
            if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                app.selection_volume(volume, false);
            }
        }

        // Sample set and additions, lit when every selected hit has them.
        ui.horizontal(|ui| {
            for (pill, set) in sample_set_pills(selection.sample_set, selection.has_custom_file).into_iter().zip([SampleSet::Soft, SampleSet::Normal, SampleSet::Drum]) {
                let text = if pill.mixed { format!("{}*", pill.label) } else { pill.label.to_string() };
                if ui.add_enabled(!pill.disabled, egui::Button::selectable(pill.active, text)).on_hover_text(&pill.title).on_disabled_hover_text(&pill.title).clicked() {
                    app.set_selection_sample_set(set);
                }
            }
        });
        if let Some(additions) = &selection.additions {
            ui.horizontal(|ui| {
                for (label, title, state, sound) in [
                    ("W", "Whistle", additions.whistle, Hitsound::Whistle),
                    ("F", "Finish", additions.finish, Hitsound::Finish),
                    ("C", "Clap", additions.clap, Hitsound::Clap),
                ] {
                    let text = if state == "mixed" { format!("{label}*") } else { label.to_string() };
                    if ui.selectable_label(state == "on", text).on_hover_text(title).clicked() {
                        app.toggle_selection_addition(sound);
                    }
                }
            });
        }
        summary(ui, RichText::new(format!("On object: {}", selection.object)).weak());
        ui.horizontal(|ui| {
            if ui.button("Duplicate").clicked() {
                app.command("duplicate");
            }
            if ui.button("Delete").clicked() {
                app.command("delete");
            }
        });
        // The rhythm gallery (Tauri `rhythmGallery.js`): stamp the selection at a musical step.
        ui.horizontal(|ui| {
            ui.label(RichText::new("Rhythm gallery").small().weak());
            // Custom… runs Pattern stamp…, whose dialog asks for the repeats and step.
            if ui.add_enabled(!app.is_busy(), egui::Button::new("Custom…").small()).on_hover_text("Pattern stamp…").clicked() {
                app.command("patternStamp");
            }
        });
        ui.horizontal_wrapped(|ui| {
            for preset in rhythm_presets(active_bar_ms(scene.pattern_stamp_step, None, None), 4.0) {
                if ui.add_enabled(!app.is_busy(), egui::Button::new(preset.label)).on_hover_text(preset.title).clicked() {
                    app.pattern_stamp(dawsu_application::PatternStampOptions { repeat_count: preset.count, step_ms: preset.step_ms, snap_to_objects: true, quantize_volumes: false, ..Default::default() });
                }
            }
        });
    });

    },
    Section::Lane => {
    collapsing(ui, "Lane", true, |ui| {
        // The active lane (click a lane's name to change it): its name, mute, solo, audition and
        // its sample, which a file from disk can replace.
        let active = app.active_lane();
        let Some(row) = lanes.rows.iter().find(|r| r.scene_row == active) else {
            summary(ui, RichText::new("Click a lane's name to pick it").weak());
            return;
        };
        let p = crate::theme::palette();
        let folder = row.group.map(crate::lanes::folder_name);
        ui.add_space(4.0);
        summary(ui, RichText::new(folder.map_or(row.name.clone(), |f| format!("{} · {f}", row.name))).size(12.0).family(crate::theme::semi_family()).color(p.text));
        if let Some(file) = scene.lanes.get(active).and_then(|l| l.sample.clone()) {
            summary(ui, RichText::new(file).size(12.0).color(p.muted));
        }
        ui.add_space(4.0);
        // Lane colour as Tauri's row: a round swatch and the colour's name; a click opens the
        // swatches, a custom colour, or clears it.
        let shown = row.colour.clone().unwrap_or_else(crate::colour::lane_grey);
        field_row(ui, "Lane colour", 32.0, |ui| {
            let name = row.colour.as_deref().map_or("None", crate::colour::tint_name);
            let g = ui.painter().layout_no_wrap(name.to_string(), egui::FontId::proportional(12.0), p.text);
            let (rect, response) = ui.allocate_exact_size(egui::vec2(g.size().x + 36.0, 26.0), egui::Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(rect, 4.0, p.hover);
            }
            ui.painter().circle_filled(egui::pos2(rect.left() + 15.0, rect.center().y), 9.0, crate::colour::colour32(&shown, 255));
            ui.painter().galley(egui::pos2(rect.left() + 30.0, rect.center().y - g.size().y / 2.0), g, p.text);
            egui::Popup::menu(&response).show(|ui| {
                if swatches(ui, app, &row.colour_key, row.colour.as_deref(), &mut state.colour_unsaved) {
                    ui.close();
                }
            });
        });
        ui.add_space(4.0);
        let lane = app.document().and_then(|d| d.composer.lanes.get(active).cloned());
        if button(ui, true, "Replace sample…").clicked()
            && let (Some(lane), Some(map)) = (lane, path.clone())
            && let Some(file) = rfd::FileDialog::new().add_filter("Sample", &["wav", "ogg", "mp3"]).pick_file()
            && let Err(error) = app.replace_lane_sample(&map, &lane, &file)
        {
            app.set_error(Some(error));
        }
    });
    }
    Section::Difficulty => {
    collapsing(ui, "Difficulty", true, |ui| {
        // The problem strip (Tauri `ProblemMap`): a click on a mark goes to its time.
        if let Some(time) = crate::problems::show_strip(ui, &crate::problems::strip_data(app, scene, &state.objects, state.view.0, state.view.1)) {
            app.seek(time);
        }
        crate::coverage::show(ui, app, scene, &mut state.coverage_filter);
        for difficulty in &scene.difficulties {
            let name = difficulty.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let current = path.as_deref() == Some(difficulty.as_path());
            if ui.selectable_label(current, name).clicked() && !current {
                app.request_open(difficulty.clone());
            }
        }
    });
    }
    Section::Bookmarks => {
    collapsing(ui, "Bookmarks", true, |ui| {
        let bookmarks: Vec<(f64, Option<String>)> =
            app.document().map(|d| d.bookmarks().iter().map(|b| (b.time.ms(), b.label.clone())).collect()).unwrap_or_default();
        if bookmarks.is_empty() {
            summary(ui, RichText::new("No bookmarks").weak());
        }
        for (time, label) in bookmarks {
            ui.horizontal(|ui| {
                if ui.link(clock(time)).on_hover_text("Go to").clicked() {
                    app.jump_to_bookmark(time);
                }
                if let Some(label) = label {
                    ui.label(label);
                }
            });
        }
        if ui.button("+ Bookmark at the playhead").clicked()
            && let Err(error) = app.add_bookmark(None)
        {
            app.set_error(Some(error));
        }
    });
    }
    Section::History => {
    // History (Tauri `InspectorHistory`): every step, newest first; a click goes back or forward to
    // it. These are hitsound edits, so Keysounds mode cannot pick one (Undo follows the roll there).
    collapsing(ui, "History", false, |ui| {
        let steps: Vec<String> = std::iter::once("Opened difficulty".to_string()).chain(scene.history.iter().cloned()).collect();
        let rows = history_rows(&steps, scene.history_position);
        egui::ScrollArea::vertical().id_salt("history").max_height(180.0).show(ui, |ui| {
            for row in rows {
                let text = if row.undone { RichText::new(&row.label).weak().italics() } else { RichText::new(&row.label) };
                let response = ui.add_enabled(!keys, egui::Button::selectable(row.current, text)).on_hover_text(&row.label);
                // The current step stays in view after an undo, a redo or a new step.
                if row.current && state.history_seen != Some(scene.history_position) {
                    response.scroll_to_me(None);
                    state.history_seen = Some(scene.history_position);
                }
                if response.clicked() {
                    app.go_to_history(row.position);
                }
            }
        });
    });
    }
    }
}

/// `osuVolumeToMidiVelocity`: a hit volume (5–100 %) as the drum VST3's MIDI velocity (1–127),
/// through the backend's own `gain_to_midi_velocity`.
pub fn osu_volume_to_midi_velocity(volume: i32) -> u8 {
    dawsu_application::drum_vst::gain_to_midi_velocity(volume as f32 / 100.0)
}

/// `velocityTier`: Ghost up to 71, Mid up to 104, Hard above.
pub fn velocity_tier(velocity: u8) -> &'static str {
    match velocity {
        ..=71 => "ghost",
        72..=104 => "mid",
        _ => "hard",
    }
}

/// `parseVolumeDisplay`'s value: one volume as it is (5 to 100), a range at its middle.
pub fn volume_slider_value(lo: i32, hi: i32) -> i32 {
    if lo == hi { lo.clamp(5, 100) } else { (f64::from(lo + hi) / 2.0 + 0.5).floor() as i32 }
}

/// One sample-set pill (`sampleSetPills`).
#[derive(Clone, Debug, PartialEq)]
pub struct SetPill {
    pub label: &'static str,
    pub active: bool,
    /// The selection mixes sample sets.
    pub mixed: bool,
    /// Custom sample files only: they keep their own filenames, so no set applies.
    pub disabled: bool,
    pub title: String,
}

/// `sampleSetPills`: Soft, Normal and Drum for the selection's set (`"mixed"` when it mixes them).
pub fn sample_set_pills(set: Option<&str>, has_custom_file: bool) -> Vec<SetPill> {
    let custom_only = has_custom_file && set.is_none();
    [("soft", "Soft"), ("normal", "Normal"), ("drum", "Drum")]
        .into_iter()
        .map(|(id, label)| SetPill {
            label,
            active: set == Some(id),
            mixed: set == Some("mixed"),
            disabled: custom_only,
            title: if custom_only { "Custom sample files keep their own filenames".into() } else { format!("Set sample set to {label}") },
        })
        .collect()
}

/// `activeBarMs`: the pattern stamp's step while its edit is open, else the bar from the beat length
/// and meter, else 2000 ms. (Tauri's scene sends no beat length, so outside the stamp edit the
/// gallery uses 2000 ms; native passes none too, to match.)
pub fn active_bar_ms(stamp_step: Option<f64>, beat_ms: Option<f64>, meter: Option<f64>) -> f64 {
    if let Some(step) = stamp_step.filter(|s| s.is_finite() && *s > 0.0) {
        return step;
    }
    match beat_ms.filter(|b| b.is_finite() && *b > 0.0) {
        Some(beat) => beat * meter.filter(|m| *m != 0.0 && m.is_finite()).unwrap_or(4.0),
        None => 2000.0,
    }
}

/// One rhythm gallery chip.
#[derive(Clone, Debug, PartialEq)]
pub struct RhythmPreset {
    pub id: &'static str,
    pub label: &'static str,
    pub step_ms: f64,
    pub count: usize,
    pub title: &'static str,
}

/// `rhythmPresets`: half-bar, bar, beat, offbeat, 1/4 roll and two bars, from the bar length.
pub fn rhythm_presets(bar_ms: f64, beats_per_bar: f64) -> Vec<RhythmPreset> {
    let bar = if bar_ms.is_finite() && bar_ms > 0.0 { bar_ms } else { 2000.0 };
    let meter = if beats_per_bar.is_finite() && beats_per_bar >= 1.0 { beats_per_bar } else { 4.0 };
    let beat = bar / meter;
    let round = |v: f64| ((v * 1000.0 + 0.5).floor() / 1000.0).max(1.0);
    vec![
        RhythmPreset { id: "half-bar", label: "1 & 3", step_ms: round(bar / 2.0), count: 4, title: "Stamp every half-bar (beats 1 & 3 or 2 & 4), 4 times" },
        RhythmPreset { id: "bar", label: "Bar", step_ms: round(bar), count: 4, title: "Stamp once per bar, 4 times" },
        RhythmPreset { id: "beat", label: "1/1", step_ms: round(beat), count: 8, title: "Stamp every beat (1/1), 8 times" },
        RhythmPreset { id: "offbeat", label: "1/2", step_ms: round(beat / 2.0), count: 8, title: "Stamp every half-beat (1/2), 8 times" },
        RhythmPreset { id: "roll", label: "1/4", step_ms: round(beat / 4.0), count: 8, title: "Stamp every quarter-beat (1/4 roll), 8 times" },
        RhythmPreset { id: "two-bars", label: "2 bars", step_ms: round(bar * 2.0), count: 4, title: "Stamp once every 2 bars, 4 times" },
    ]
}

/// One History row (`historyRows`).
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryRow {
    pub label: String,
    pub position: usize,
    pub current: bool,
    /// After the current step: undone, and Redo brings it back.
    pub undone: bool,
}

/// `historyRows`: the steps newest first; steps after the current one are undone.
pub fn history_rows(steps: &[String], position: usize) -> Vec<HistoryRow> {
    steps.iter().enumerate().rev().map(|(index, label)| HistoryRow { label: label.clone(), position: index, current: index == position, undone: index > position }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tauri's rhythm-gallery cases.
    #[test]
    fn the_rhythm_gallery_reads_as_tauri_s() {
        assert_eq!(active_bar_ms(Some(1500.0), None, None), 1500.0);
        assert_eq!(active_bar_ms(None, Some(400.0), Some(3.0)), 1200.0);
        assert_eq!(active_bar_ms(None, None, None), 2000.0);
        let steps: Vec<(&str, f64, usize)> = rhythm_presets(2000.0, 4.0).iter().map(|p| (p.id, p.step_ms, p.count)).collect();
        assert_eq!(steps, vec![("half-bar", 1000.0, 4), ("bar", 2000.0, 4), ("beat", 500.0, 8), ("offbeat", 250.0, 8), ("roll", 125.0, 8), ("two-bars", 4000.0, 4)]);
        assert_eq!(rhythm_presets(1846.153846, 4.0)[4].step_ms, 115.385);
    }

    /// Tauri's inspector-v2 cases: a mixed volume sits at its middle; custom-file-only selections
    /// cannot take a sample set; a mixed set marks every pill.
    #[test]
    fn mixed_volumes_and_sets_read_as_tauri_s() {
        assert_eq!((volume_slider_value(80, 80), volume_slider_value(60, 80), volume_slider_value(61, 80)), (80, 70, 71));
        let standard = sample_set_pills(Some("soft"), false);
        assert!(standard[0].active && standard.iter().all(|p| !p.disabled && !p.mixed));
        let custom = sample_set_pills(None, true);
        assert!(custom.iter().all(|p| p.disabled) && custom[0].title.contains("Custom sample files"));
        assert!(sample_set_pills(Some("mixed"), false).iter().all(|p| p.mixed && !p.active));
    }

    /// Tauri's inspector-bookmarks test: newest first, the current step marked, later ones undone.
    #[test]
    fn history_rows_list_the_newest_step_first() {
        let steps: Vec<String> = ["Opened difficulty", "Draw hit", "Move 4 hits"].map(String::from).to_vec();
        let row = |label: &str, position, current, undone| HistoryRow { label: label.into(), position, current, undone };
        assert_eq!(history_rows(&steps, 1), vec![row("Move 4 hits", 2, false, true), row("Draw hit", 1, true, false), row("Opened difficulty", 0, false, false)]);
        assert!(history_rows(&[], 0).is_empty());
    }
    use crate::timeline::Row;

    fn row(name: &str, set: &str, volumes: &[Option<i32>], selected: &[bool]) -> Row {
        Row {
            scene_row: 0,
            key: String::new(),
            members: vec![0],
            keys: Vec::new(),
            colour_key: String::new(),
            colour: None,
            name: name.into(),
            set: set.into(),
            group: None,
            muted: false,
            solo: false,
            family: None,
            family_head: false,
            layer: false,
            can_add_layer: false,
            remove: None,
            can_replace: false,
            default_name: String::new(),
            hit_count: 0,
            source_key: String::new(),
            vst: None,
            gains: Vec::new(),
            on_object: Vec::new(),
            hits_ms: vec![0.0; volumes.len()],
            volumes: volumes.to_vec(),
            selected: selected.to_vec(),
        }
    }

    #[test]
    fn the_summary_reads_the_selected_hits() {
        let lanes = Lanes {
            rows: vec![
                row("Clap", "Soft", &[Some(60), Some(80), Some(100)], &[true, true, false]),
                row("Normal", "Soft · skin", &[Some(40)], &[false]),
                row("Whistle", "Drum", &[None, Some(70)], &[true, true]),
            ],
            header: Vec::new(),
            hidden_skin: 0,
            overview: Vec::new(),
        };
        // The muted hit (None) counts for no volume; the unselected 100% and 40% stay out.
        assert_eq!(selected_volume_range(&lanes), Some((60, 80)));
        assert_eq!(selected_sounds(&lanes), "Clap (Soft) +1");
        let none = Lanes { rows: vec![row("Clap", "Soft", &[Some(60)], &[false])], header: Vec::new(), hidden_skin: 0, overview: Vec::new() };
        assert_eq!(selected_volume_range(&none), None);
        assert_eq!(selected_sounds(&none), "");
        // A drum row has no set.
        let drum = Lanes { rows: vec![row("Snare 2", "", &[Some(100)], &[true])], header: Vec::new(), hidden_skin: 0, overview: Vec::new() };
        assert_eq!(selected_sounds(&drum), "Snare 2");
    }

    /// Tauri's velocity-lane test: the readout's velocity and its tier.
    #[test]
    fn the_drum_velocity_reads_as_tauri_s() {
        assert_eq!([0, 50, 80, 100].map(osu_volume_to_midi_velocity), [1, 64, 102, 127]);
        assert_eq!([50, 71, 72, 104, 105].map(velocity_tier), ["ghost", "ghost", "mid", "mid", "hard"]);
    }
}
