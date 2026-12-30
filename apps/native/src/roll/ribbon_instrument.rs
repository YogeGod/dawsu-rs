//! Mode-switched top-ribbon instrument well and shared instrument picker menu for Keysounds mode.

use super::{Ask, Roll};
use crate::keysounds::{self as ks, Summary};
use dawsu_application::Application;
use dawsu_application::free_soundfonts::FREE_SOUNDFONTS;
use eframe::egui::{self, Color32, RichText, vec2};
use serde_json::json;

pub(super) const BUILTIN_SYNTH: &str = "Built-in synth";

fn has_external_instrument(t: &ks::Track) -> bool {
    t.has_vst3 || t.is_soundfont || t.vst3_path.as_deref().is_some_and(|p| !p.trim().is_empty())
}

/// Human-readable active instrument label for a keysound track (stripping internal ` (vst3-N)` IDs).
pub(super) fn clean_instrument_name(track: Option<&ks::Track>) -> String {
    let Some(t) = track else {
        return BUILTIN_SYNTH.to_string();
    };
    if !has_external_instrument(t) || t.instrument.trim().is_empty() {
        return BUILTIN_SYNTH.to_string();
    }
    match t.instrument.rfind(" (vst3-") {
        Some(at) if t.instrument.ends_with(')') => t.instrument[..at].to_string(),
        _ => t.instrument.clone(),
    }
}

/// The scanned plug-ins a keysound track may use: instruments only, sorted by name.
pub(super) fn instrument_choices(summary: &Summary) -> Vec<&ks::Plugin> {
    let mut choices: Vec<&ks::Plugin> = summary.vst3_plugins.iter().filter(|p| p.is_instrument).collect();
    choices.sort_by_key(|p| p.name.to_lowercase());
    choices
}

fn ensure_active_track_id(app: &mut Application, roll: &mut Roll, track: Option<&ks::Track>) -> Option<u64> {
    if let Some(t) = track {
        return Some(t.id);
    }
    roll.run(app, Ask::AddTrack);
    roll.track_id()
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() > max_chars { format!("{}…", text.chars().take(max_chars.saturating_sub(1)).collect::<String>()) } else { text.to_string() }
}

fn load_soundfont(track: u64, path: &std::path::Path) -> Ask {
    Ask::Send(json!({ "kind": "load_soundfont", "trackId": track, "path": path.to_string_lossy(), "presetIndex": 0 }))
}

/// The free instruments: a click loads one, after dawsu! downloaded it the first time.
fn free_soundfonts(ui: &mut egui::Ui, app: &mut Application, roll: &mut Roll, track: Option<&ks::Track>, asks: &mut Vec<Ask>) {
    ui.set_max_width(300.0);
    ui.label(RichText::new("Public domain (CC0), by the FreePats project. You may use the sounds in any map, also ranked ones.").small().weak());
    let running = app.free_soundfont_progress();
    for (index, font) in FREE_SOUNDFONTS.iter().enumerate() {
        ui.horizontal(|ui| {
            if let Some((_, part)) = running.filter(|(font, _)| *font == index) {
                ui.add(egui::ProgressBar::new(part).desired_width(190.0).text(format!("{} {:.0}%", font.name, part * 100.0)));
                if ui.button("Cancel").clicked() {
                    app.cancel_free_soundfont();
                }
                return;
            }
            let file = app.free_soundfont_file(font);
            let label = if file.is_some() { font.name.to_string() } else { format!("{} · download {:.0} MB", font.name, (font.size as f64 / 1e6).max(1.0)) };
            let button = crate::controls::add_enabled(ui, file.is_some() || running.is_none(), egui::Button::new(label))
                .on_hover_text(font.about)
                .on_disabled_hover_text("Another SoundFont is downloading.");
            if button.clicked()
                && let Some(track) = ensure_active_track_id(app, roll, track)
            {
                if let Some(path) = file {
                    asks.push(load_soundfont(track, &path));
                    ui.close();
                } else if let Err(error) = app.download_free_soundfont(index, track) {
                    app.set_error(Some(error));
                }
            }
            if ui.small_button("Page").on_hover_text(font.page()).clicked()
                && let Err(error) = dawsu_application::folders::open_external_url(&font.page())
            {
                app.set_error(Some(error));
            }
        });
    }
}

/// Loads a free instrument on the track that asked for it, once its download is finished.
pub(super) fn poll_free_soundfont(ctx: &egui::Context, app: &mut Application, roll: &mut Roll) {
    if app.free_soundfont_progress().is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    match app.take_free_soundfont() {
        None => {}
        Some(Err(error)) => app.set_error(Some(error)),
        Some(Ok(font)) => match font.track.filter(|id| roll.summary.as_ref().is_some_and(|s| s.tracks.iter().any(|t| t.id == *id))) {
            Some(track) => roll.run(app, load_soundfont(track, &font.path)),
            None => crate::toasts::show(crate::toasts::Input {
                tone: "success",
                title: format!("{} is downloaded", font.name),
                body: "Choose it under Free SoundFonts in the instrument menu.".into(),
                ..Default::default()
            }),
        },
    }
}

/// Shared instrument picker menu body used by both the top ribbon instrument pill and Left Inspector.
pub(super) fn show_instrument_picker_menu(
    ui: &mut egui::Ui,
    app: &mut Application,
    roll: &mut Roll,
    summary: &Summary,
    track: Option<&ks::Track>,
    id_salt: &str,
    asks: &mut Vec<Ask>,
) {
    let choices = instrument_choices(summary);
    let has_external = track.is_some_and(has_external_instrument);
    let status = if roll.scanning {
        "Scanning VST3 plug-ins… the first scan takes a few minutes"
    } else if summary.sidecar_available {
        "VST3 host ready"
    } else {
        "Built-in synth mode"
    };
    ui.label(RichText::new(status).weak().small());
    ui.separator();

    ui.label(RichText::new("Built-in").strong().small());
    if ui.add(egui::Button::selectable(!has_external, BUILTIN_SYNTH)).clicked() {
        if let Some(t) = track.filter(|_| has_external) {
            asks.push(Ask::Send(json!({ "kind": "clear_instrument", "trackId": t.id })));
        }
        ui.close();
    }

    if let Some(t) = track
        && let Some(last_name) = app.last_vst3_instrument_offer(t.id).map(str::to_string)
        && crate::controls::add_enabled(ui, summary.sidecar_available && !roll.loading_vst3, egui::Button::new(format!("Load last instrument ({last_name})")))
            .on_disabled_hover_text(if roll.loading_vst3 { "Loading VST3 instrument…" } else { "VST3 host unavailable" })
            .clicked()
    {
        match app.spawn_keysounds_load_last_vst3(t.id) {
            Ok(_) => roll.loading_vst3 = true,
            Err(error) => app.set_error(Some(format!("Load VST3: {error}"))),
        }
        ui.close();
    }

    ui.label(RichText::new("VST3 instruments").strong().small());
    if choices.is_empty() {
        ui.label(RichText::new(if roll.scanning { "Scanning…" } else { "None found: Scan VST3" }).weak());
    }
    let query = if choices.is_empty() { String::new() } else { crate::list_filter::bar(ui, (id_salt, "filter"), "Type to filter instruments…") };
    let label_of = |p: &&ks::Plugin| if p.vendor.is_empty() { p.name.clone() } else { format!("{} · {}", p.name, p.vendor) };
    let matches = crate::list_filter::filter_indices(&choices, &query, label_of);
    egui::ScrollArea::vertical().id_salt(id_salt).max_height(320.0).show(ui, |ui| {
        if !choices.is_empty() && matches.is_empty() {
            crate::list_filter::empty_notice(ui, &query);
        }
        for idx in matches {
            let plugin = choices[idx];
            let active = ks::is_track_vst3_active(track, &plugin.id, &plugin.path);
            let label = label_of(&plugin);
            if crate::controls::add_enabled(ui, summary.sidecar_available && !roll.loading_vst3, egui::Button::selectable(active, label))
                .on_disabled_hover_text(if roll.loading_vst3 { "Loading VST3 instrument…" } else { "VST3 host unavailable" })
                .clicked()
            {
                if !active
                    && !roll.loading_vst3
                    && let Some(tid) = ensure_active_track_id(app, roll, track)
                {
                    match app.spawn_keysounds_load_vst3(tid, std::path::PathBuf::from(&plugin.path), Some(plugin.id.clone()), plugin.name.clone()) {
                        Ok(()) => roll.loading_vst3 = true,
                        Err(error) => app.set_error(Some(format!("Load VST3: {error}"))),
                    }
                }
                ui.close();
            }
        }
    });
    ui.separator();
    if ui.button("Load SFZ / SF2…").clicked() {
        if let Some(path) = rfd::FileDialog::new().set_title("Choose SoundFont or SFZ instrument").add_filter("SoundFont / SFZ", &["sf2", "sfz"]).pick_file()
            && let Some(tid) = ensure_active_track_id(app, roll, track)
        {
            asks.push(load_soundfont(tid, &path));
        }
        ui.close();
    }
    if dawsu_application::stem_separation::STEM_SEPARATION_SUPPORTED {
        crate::controls::submenu(ui, "Free SoundFonts", |ui| free_soundfonts(ui, app, roll, track, asks));
    }
    if crate::controls::add_enabled(ui, !roll.scanning, egui::Button::new(if roll.scanning { "Scanning…" } else { "Scan VST3" }))
        .on_disabled_hover_text("VST3 scan already in progress")
        .clicked()
    {
        app.spawn_vst3_scan(false);
        roll.scanning = true;
    }
    crate::menus::free_plugins::button(ui);
}

/// Top-ribbon Keysounds instrument well (`[🎹 <Instrument> ▾] [Open plugin] [Instrument ▾]`).
pub fn show_instrument_well(ui: &mut egui::Ui, app: &mut Application, roll: &mut Roll, compact: bool) {
    if roll.summary.is_none() && app.document().is_some() {
        roll.refresh(app);
    }
    let summary = roll.summary.clone();
    let track = summary.as_deref().and_then(Summary::active);
    let has_external = track.is_some_and(has_external_instrument);
    let loaded_vst3 = track.is_some_and(|t| t.has_vst3);
    let full_name = clean_instrument_name(track);
    let mut asks = Vec::new();

    crate::chrome::well(ui, 32.0, |ui| {
        use crate::controls::{Way, arrow};
        ui.spacing_mut().button_padding.x = 5.0;
        let p = crate::theme::palette();
        let ink = if has_external { crate::ribbon::active_face(&p).2 } else { p.text };
        let button = if compact {
            match crate::chrome::icon(ui.ctx(), "Piano") {
                Some(t) => egui::Button::image(egui::Image::new((t.id(), vec2(13.0, 13.0))).tint(ink)).min_size(vec2(24.0, 26.0)),
                None => egui::Button::new(RichText::new("🎹").size(11.0).color(ink)).min_size(vec2(24.0, 26.0)),
            }
        } else {
            let short = truncate_chars(&full_name, 14);
            let text = (RichText::new(short).size(12.0).color(ink), arrow(Way::Down, ink));
            match crate::chrome::icon(ui.ctx(), "Piano") {
                Some(t) => egui::Button::new((egui::Image::new((t.id(), vec2(13.0, 13.0))).tint(ink), text)).min_size(vec2(0.0, 26.0)),
                None => egui::Button::new(text).min_size(vec2(0.0, 26.0)),
            }
        };
        let button = crate::controls::lit(button, has_external).corner_radius(crate::theme::RADIUS_SMALL);
        let stay = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let menu = egui::containers::menu::MenuButton::from_button(button).config(stay).ui(ui, |ui| {
            if let Some(ref summary) = summary {
                show_instrument_picker_menu(ui, app, roll, summary, track, "ribbon-ks-instruments", &mut asks);
            } else {
                ui.label(RichText::new("Open a beatmap to choose an instrument.").weak().small());
            }
        });
        menu.0.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Track instrument"));
        if has_external {
            crate::controls::focus_ring(ui, menu.0.rect, &menu.0);
        }
        menu.0.on_hover_text(format!("Keysounds instrument: {full_name}. Click to choose Built-in synth, VST3, or SFZ/SF2"));

        if !compact {
            let edit = crate::controls::enabled_ui(ui, loaded_vst3, |ui| {
                crate::chrome::icon_button(ui, "EditInstrument", vec2(26.0, 26.0), 13.0, Color32::TRANSPARENT, p.selected, false, p.text)
            })
            .inner;
            edit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, loaded_vst3, "Open plugin editor"));
            let edit = edit
                .on_hover_ui(|ui| {
                    if loaded_vst3 {
                        ui.label(format!("Open {full_name}'s window"));
                    }
                })
                .on_disabled_hover_text("Load a VST3 instrument on this track first.");
            if edit.clicked()
                && let Some(t) = &track
            {
                asks.push(Ask::Send(json!({ "kind": "open_editor", "trackId": t.id })));
            }
        }

        let inst_btn = egui::Button::new(arrow(Way::Down, p.text))
            .fill(Color32::TRANSPARENT)
            .corner_radius(crate::theme::RADIUS_SMALL)
            .min_size(vec2(if compact { 18.0 } else { 20.0 }, 26.0));
        let any_notes = summary.as_ref().is_some_and(|s| s.tracks.iter().any(|t| t.note_count > 0));
        let dirty = summary.as_ref().is_some_and(|s| s.dirty);
        let (inst_resp, _) = egui::containers::menu::MenuButton::from_button(inst_btn).ui(ui, |ui| {
            if crate::controls::add_enabled(ui, loaded_vst3, egui::Button::new("Open plugin editor"))
                .on_disabled_hover_text("Load a VST3 instrument on this track first.")
                .clicked()
                && let Some(t) = &track
            {
                asks.push(Ask::Send(json!({ "kind": "open_editor", "trackId": t.id })));
                ui.close();
            }
            if ui.button("Load SFZ / SF2…").clicked() {
                if let Some(path) =
                    rfd::FileDialog::new().set_title("Choose SoundFont or SFZ instrument").add_filter("SoundFont / SFZ", &["sf2", "sfz"]).pick_file()
                    && let Some(tid) = ensure_active_track_id(app, roll, track)
                {
                    asks.push(load_soundfont(tid, &path));
                }
                ui.close();
            }
            if ui.button("Bounce & Deduplicate…").clicked() {
                roll.bounce = true;
                ui.close();
            }
            let export_disabled_tip = if roll.generating { "Keysounds export is already in progress" } else { "Add notes on a keysound track first." };
            let original = roll.summary.as_ref().is_some_and(|s| s.performance["edited"] == true);
            if crate::controls::add_enabled(
                ui,
                any_notes && !roll.generating,
                egui::Button::new(if original { "Export original notes" } else { "Export to Hitsounds" }),
            )
            .on_hover_text("One sound per original note. Generate [Keysounds] preserves key assignments and playing styles.")
            .on_disabled_hover_text(export_disabled_tip)
            .clicked()
            {
                roll.export_notes(ui, app, original);
                ui.close();
            }
            if crate::controls::add_enabled(ui, any_notes && !roll.generating, egui::Button::new("Generate [Keysounds]"))
                .on_disabled_hover_text(export_disabled_tip)
                .clicked()
            {
                roll.spawn_generate_diff(ui, app);
                ui.close();
            }
            ui.separator();
            if ui.button(if dirty { "Save keysound project •" } else { "Save keysound project" }).clicked() {
                asks.push(crate::keysound_files::save());
                ui.close();
            }
            if ui.button("Save keysounds as…").clicked() {
                asks.extend(crate::keysound_files::ask_save_as(app));
                ui.close();
            }
            if ui.button("Open keysound project…").clicked() {
                asks.extend(crate::keysound_files::ask_open());
                ui.close();
            }
            if crate::controls::add_enabled(ui, !roll.scanning, egui::Button::new(if roll.scanning { "Scanning…" } else { "Scan VST3" }))
                .on_disabled_hover_text("VST3 scan already in progress")
                .clicked()
            {
                app.spawn_vst3_scan(false);
                roll.scanning = true;
                ui.close();
            }
        });
        inst_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Instrument"));
        inst_resp.on_hover_text("Instrument, bounce, and project actions for Keysounds");
    });

    for ask in asks {
        roll.run(app, ask);
    }
}
