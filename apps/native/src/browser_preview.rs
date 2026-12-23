//! Shared Design C preview and actions for the Media dock and F3.

use crate::browser::outline_bars;
use crate::browser_table::format_compact_duration;
use dawsu_application::media_pool::AudioFileMetadata;
use dawsu_application::media_preview::MediaPreviewSnapshot;
use eframe::egui::{self, Color32, CornerRadius, FontId, RichText, Sense, Stroke};

pub enum PreviewAction {
    TogglePlay,
    PlayOrRestart,
    ToggleAutoPlay,
    ToggleSimilar,
    EditSample,
    Select,
    Import,
    /// "Start at hit": cut the silence before the hit when a sample goes into the map.
    ToggleTrimToAttack,
    /// Optional multi-select / pack mode: match samples by osu! slot to replace existing lanes.
    ToggleAutoFitPack,
    ToggleFavorite,
    /// Mapset-only: ask to delete selected sample file(s) from the open mapset folder.
    DeleteMapset,
}

pub struct PreviewFooterState<'a> {
    pub auto_play: bool,
    pub similar_active: bool,
    pub selected_count: usize,
    pub selected_is_flac: bool,
    pub file: Option<&'a str>,
    pub short: String,
    pub target: Option<String>,
    pub blocked: Option<&'static str>,
    pub slider: bool,
    pub secondary: String,
    pub can_delete_mapset: bool,
    /// Keysounds hides the lanes a delete would take along.
    pub keysounds: bool,
    pub auto_fit_pack: bool,
    pub trim_to_attack: bool,
    pub favorite: Option<bool>,
    pub wave_h: f32,
    pub notes: Vec<(String, Color32)>,
}

/// Formats tabular preview metadata (`0.42s · 48k · 24b`, or `0.51s · 44.1k · OGG` for lossy).
pub fn format_preview_meta(duration_ms: f64, meta: Option<AudioFileMetadata>) -> String {
    let dur = format_compact_duration(duration_ms);
    let Some(meta) = meta else {
        return dur;
    };
    let rate = if meta.sample_rate == 0 {
        String::new()
    } else if meta.sample_rate.is_multiple_of(1000) {
        format!("{}k", meta.sample_rate / 1000)
    } else {
        format!("{:.1}k", f64::from(meta.sample_rate) / 1000.0)
    };
    let tail = if let Some(bits) = meta.bit_depth {
        format!("{bits}b")
    } else if meta.codec.is_lossy() {
        meta.codec.short_label().to_string()
    } else {
        String::new()
    };
    match (rate.is_empty(), tail.is_empty()) {
        (true, true) => dur,
        (false, true) => format!("{dur} · {rate}"),
        (true, false) => format!("{dur} · {tail}"),
        (false, false) => format!("{dur} · {rate} · {tail}"),
    }
}

/// Keep the suffix (including the file extension or lane number) when space runs out.
pub(crate) fn fit(ui: &egui::Ui, value: &str, font: &FontId, width: f32) -> String {
    let fits = |s: &str| ui.painter().layout_no_wrap(s.to_owned(), font.clone(), Color32::WHITE).size().x <= width;
    if fits(value) {
        return value.to_owned();
    }
    let chars: Vec<_> = value.chars().collect();
    let mut lo = 0;
    let mut hi = chars.len();
    let mut best = "…".to_string();
    while hi > lo + 1 {
        let n = (hi + lo) / 2;
        let tail = n.min(6.max(n / 3));
        let candidate = format!("{}…{}", chars[..n - tail].iter().collect::<String>(), chars[chars.len() - tail..].iter().collect::<String>());
        if fits(&candidate) {
            best = candidate;
            lo = n;
        } else {
            hi = n;
        }
    }
    best
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Style {
    Assign,
    Group,
    Other,
    Toggle(bool),
}

pub(crate) fn button(ui: &mut egui::Ui, label: &str, size: egui::Vec2, style: Style, reason: Option<&str>, tip: &str) -> egui::Response {
    let p = crate::theme::palette();
    let (fill, ink, border) = match style {
        _ if reason.is_some() => (egui::Color32::TRANSPARENT, crate::theme::off_ink(ui), p.border),
        Style::Assign => (p.accent, p.accent_ink, p.accent),
        Style::Group | Style::Toggle(true) => {
            let (fill, edge, ink) = crate::ribbon::active_face(&p);
            (fill, ink, edge.color)
        }
        _ => (p.control, p.text, p.selected),
    };
    let font = match style {
        Style::Assign => crate::theme::semibold(if size.x >= 157.0 && size.y < 48.0 { 13. } else { 12.5 }),
        Style::Group => crate::theme::semibold(12.),
        Style::Toggle(_) => FontId::proportional(11.7),
        Style::Other => FontId::proportional(12.),
    };
    let enabled = reason.is_none();
    let (rect, r) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::focusable_noninteractive() });
    let stroke = if r.has_focus() {
        p.focus
    } else if enabled && r.hovered() {
        p.accent
    } else {
        border
    };
    ui.painter().rect(
        rect,
        crate::theme::RADIUS_SMALL,
        match style {
            _ if !enabled || !r.hovered() => fill,
            Style::Assign => p.focus,
            _ => fill.gamma_multiply(1.15),
        },
        Stroke::new(if r.has_focus() { 2. } else { 1. }, stroke),
        egui::StrokeKind::Inside,
    );
    if matches!(label, "Play preview" | "Stop preview") {
        let c = rect.center();
        if label == "Stop preview" {
            ui.painter().rect_filled(egui::Rect::from_center_size(c, egui::vec2(10., 10.)), crate::theme::RADIUS_MARK, ink);
        } else {
            ui.painter().add(egui::Shape::convex_polygon(vec![c + egui::vec2(-4., -6.), c + egui::vec2(6., 0.), c + egui::vec2(-4., 6.)], ink, Stroke::NONE));
        }
    } else {
        let lines = label.lines().count();
        for (i, line) in label.lines().enumerate() {
            let y = (i as f32 - (lines as f32 - 1.) * 0.5) * 18.;
            ui.painter().text(rect.center() + egui::vec2(0., y), egui::Align2::CENTER_CENTER, fit(ui, line, &font, size.x - 10.), font.clone(), ink);
        }
    }
    let name = label.replace('\n', " ");
    r.widget_info(|| match style {
        Style::Toggle(on) => egui::WidgetInfo::selected(egui::Role::Button, enabled, on, &name),
        _ => egui::WidgetInfo::labeled(egui::Role::Button, enabled, &name),
    });
    let detail = match reason {
        Some("Choose an editable lane.") => "Choose an editable lane. Click the lane you want to replace.",
        Some("Slider body is read-only.") => "Slider body is read-only. Choose another lane.",
        Some("Select a visible sample.") => "Select a visible sample. Clear the filter to see earlier picks.",
        Some("Sample not found.") => "Sample not found. Refresh the file list.",
        Some("Open a difficulty first.") => "Open a difficulty first. You can still browse samples.",
        Some("Finish the current edit.") => "Finish the current edit. Release the pointer, then try again.",
        Some("Preview unavailable.") => tip,
        _ => reason.unwrap_or(tip),
    };
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_description(detail);
        if !enabled {
            node.set_disabled();
        }
    });
    if r.has_focus() && !r.hovered() {
        egui::Tooltip::for_enabled(&r).show(|ui| {
            ui.label(detail);
        });
    }
    r.on_hover_text(detail)
}

fn play_reason(snap: Option<&MediaPreviewSnapshot>) -> Option<&'static str> {
    match snap {
        None => Some("Choose a sample."),
        Some(s) if s.loading => Some("Loading preview…"),
        Some(s) if s.error.is_some() => Some("Preview unavailable."),
        Some(s) if s.duration_ms <= 0. => Some("No audio to preview."),
        _ => None,
    }
}

pub fn show(ui: &mut egui::Ui, snapshot: Option<&MediaPreviewSnapshot>, footer: PreviewFooterState<'_>) -> Option<PreviewAction> {
    let p = crate::theme::palette();
    let mut action = None;
    let w = ui.available_width();
    let wide = w >= 240.;
    let target = footer.target.as_deref();
    let assign = target.map_or_else(|| "Assign".into(), |t| format!("Assign to {t}"));
    let measure = |s: &str| ui.painter().layout_no_wrap(s.to_owned(), crate::theme::semibold(if wide { 13. } else { 12.5 }), p.text).size().x;
    let inline = wide && measure(&assign) <= 141. && matches!(footer.secondary.as_str(), "Add lane" | "Show lane");
    let wrap = measure(&assign) > w - 18.;
    let assignment = if wrap { assign.replacen("Assign to ", "Assign to\n", 1) } else { assign };
    let assign_h = if wrap { 48. } else { 32. };
    let play_block = play_reason(snapshot);
    let lane_block =
        footer.blocked.or_else(|| target.is_none().then_some(if footer.slider { "Slider body is read-only." } else { "Choose an editable lane." }));
    let play_notice = play_block.filter(|&msg| msg != "Loading preview…");
    let reason = lane_block
        .or(footer.selected_is_flac.then_some("FLAC converts to WAV."))
        .or(play_notice)
        .filter(|&msg| !(footer.file.is_none() && msg == "Choose a sample."));
    let height = footer.wave_h + 91. + assign_h + if inline { 0. } else { 38. } + if reason.is_some() { 24. } else { 0. } + 40.;
    ui.allocate_ui_with_layout(egui::vec2(w, height), egui::Layout::top_down(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6., 6.);
        let (header, info) = ui.allocate_exact_size(egui::vec2(w, 46.), Sense::hover());
        ui.painter().hline(header.x_range(), header.top(), Stroke::new(1., p.selected));
        ui.painter().text(header.left_top() + egui::vec2(0., 16.), egui::Align2::LEFT_CENTER, "Preview", FontId::proportional(12.), p.muted);
        let font = crate::theme::semibold(if wide { 14. } else { 13. });
        ui.painter().text(header.right_top() + egui::vec2(0., 16.), egui::Align2::RIGHT_CENTER, fit(ui, &footer.short, &font, w - 55.), font, p.text);
        let file = footer.file.unwrap_or("Choose a sample");
        let font = FontId::proportional(12.);
        ui.painter().text(header.left_top() + egui::vec2(0., 38.), egui::Align2::LEFT_CENTER, fit(ui, file, &font, w), font, p.muted);
        info.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("Preview · {} · {file}", footer.short)));
        info.on_hover_ui(|ui| {
            ui.label(file);
            if let Some(s) = snapshot {
                ui.monospace(format_preview_meta(s.duration_ms, s.metadata));
            }
            for (note, color) in &footer.notes {
                ui.colored_label(*color, note);
            }
        });
        ui.horizontal(|ui| {
            ui.set_height(footer.wave_h);
            let playing = snapshot.is_some_and(|s| s.playing);
            let label = if playing { "Stop preview" } else { "Play preview" };
            let play_tip = snapshot.and_then(|s| s.error.as_deref()).unwrap_or(label);
            let play = button(ui, label, egui::vec2(28., 28.), Style::Toggle(playing), play_block, play_tip);
            play.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, play_block.is_none(), label));
            if play.clicked() && play_block.is_none() {
                action = Some(PreviewAction::TogglePlay);
            }
            ui.add_space(4.);
            let (wave_rect, wave_resp) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), footer.wave_h), if play_block.is_none() { Sense::click() } else { Sense::hover() });
            let inner = wave_rect.shrink(1.);
            if snapshot.is_some_and(|s| s.loading) {
                ui.painter().text(inner.center(), egui::Align2::CENTER_CENTER, "Loading…", FontId::proportional(12.), p.muted);
            } else if let Some(error) = snapshot.and_then(|s| s.error.as_deref()) {
                wave_resp.on_hover_text(error);
                ui.painter().hline(inner.x_range(), inner.center().y, Stroke::new(1., p.border));
            } else if play_block.is_some() {
                ui.painter().hline(inner.x_range(), inner.center().y, Stroke::new(1., p.border));
            } else if let Some(wave) = snapshot.and_then(|s| s.wave.as_ref()) {
                let snap = snapshot.expect("wave comes from the snapshot");
                crate::browser::wave_paint::paint_wave(ui.painter(), inner, &wave.wave, p.accent_text(), 1.0);
                crate::browser::wave_paint::paint_attack(ui.painter(), inner, wave.attack, snap.duration_ms as f32);
                if snap.playing && snap.duration_ms > 0.0 {
                    let px = inner.left() + inner.width() * (snap.position_ms / snap.duration_ms).clamp(0.0, 1.0) as f32;
                    ui.painter()
                        .line_segment([egui::pos2(px, wave_rect.top() + 3.0), egui::pos2(px, wave_rect.bottom() - 3.0)], Stroke::new(1.5, Color32::WHITE));
                    ui.ctx().request_repaint();
                }
                if wave_resp.on_hover_text("Click the waveform to play it again").clicked() {
                    action = Some(PreviewAction::PlayOrRestart);
                }
            } else if let Some(outline) = snapshot.and_then(|s| s.outline.as_ref()) {
                let peaks: Vec<f64> = outline.peaks.iter().map(|v| f64::from(*v)).collect();
                let bars = outline_bars(&peaks);
                let playhead_frac = snapshot.filter(|s| s.playing && s.duration_ms > 0.0).map(|s| (s.position_ms / s.duration_ms).clamp(0.0, 1.0) as f32);
                let playhead_x = playhead_frac.map(|f| inner.left() + inner.width() * f);

                if !bars.is_empty() {
                    let step_w = f64::from(inner.width()) / bars.len() as f64;
                    let h = f64::from(inner.height());
                    let wave = p.accent_text();
                    for (x, y, width, height) in bars {
                        let min_x = inner.left() + (x * step_w) as f32;
                        let bar_w = ((width * step_w) as f32).max(1.5);
                        let min_y = inner.top() + (y * h) as f32;
                        let bar_h = ((height * h) as f32).max(2.0);
                        let bar_rect = egui::Rect::from_min_size(egui::pos2(min_x, min_y), egui::vec2(bar_w, bar_h));
                        let color = match playhead_x {
                            Some(px) if bar_rect.center().x <= px => wave,
                            Some(_) => Color32::from_rgba_unmultiplied(p.muted.r(), p.muted.g(), p.muted.b(), 140),
                            None => wave.gamma_multiply(0.73),
                        };
                        ui.painter().rect_filled(bar_rect, CornerRadius::same(crate::theme::RADIUS_MARK), color);
                    }
                }
                if let Some(px) = playhead_x {
                    ui.painter()
                        .line_segment([egui::pos2(px, wave_rect.top() + 3.0), egui::pos2(px, wave_rect.bottom() - 3.0)], Stroke::new(1.5, Color32::WHITE));
                    ui.ctx().request_repaint();
                }
                if wave_resp.on_hover_text("Click waveform to replay").clicked() {
                    action = Some(PreviewAction::PlayOrRestart);
                }
            } else {
                ui.painter()
                    .line_segment([egui::pos2(inner.left(), inner.center().y), egui::pos2(inner.right(), inner.center().y)], Stroke::new(1.0, p.border));
            }
        });
        let half = (w - 6.) / 2.;
        ui.horizontal(|ui| {
            let size = egui::vec2(half, 25.);
            if button(ui, "Auto-play", size, Style::Toggle(footer.auto_play), None, "Play a sample when you select it").clicked() {
                action = Some(PreviewAction::ToggleAutoPlay);
            }
            if button(
                ui,
                "Start at hit",
                size,
                Style::Toggle(footer.trim_to_attack),
                None,
                "Trim leading silence from imported copies. Mapset originals stay unchanged.",
            )
            .clicked()
            {
                action = Some(PreviewAction::ToggleTrimToAttack);
            }
        });
        if let Some(msg) = reason {
            let color = if msg == "FLAC converts to WAV." { p.accent_text() } else { p.warning };
            ui.allocate_ui_with_layout(egui::vec2(w, 18.), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(RichText::new(msg).size(12.).color(color));
            });
        }
        let batch = footer.selected_count > 1;
        let tip = match target {
            Some(t) if batch => format!("Assign only {} to {t}.", footer.short),
            Some(t) => format!("Use {} for all editable hits on {t}.", footer.short),
            None => "Choose another lane.".to_owned(),
        };
        let secondary_tip = match footer.secondary.as_str() {
            "Show lane" => "Reveal and activate the existing lane.",
            "Add lane" => "Add this sample as a new lane.",
            "Add or show lane" => "Use the existing lane if found, or add a new one.",
            _ if footer.auto_fit_pack => crate::browser::facets_ui::AUTO_FIT_TOOLTIP,
            _ => "Add or reveal lanes for the selected files.",
        };
        let secondary = |ui: &mut egui::Ui, width| {
            button(ui, &footer.secondary, egui::vec2(width, 32.), if batch { Style::Group } else { Style::Other }, footer.blocked, secondary_tip).clicked()
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            if button(ui, &assignment, egui::vec2(if inline { w - 83. } else { w }, assign_h), Style::Assign, lane_block, &tip).clicked()
                && lane_block.is_none()
            {
                action = Some(PreviewAction::Select);
            }
            if inline && secondary(ui, 75.) && footer.blocked.is_none() {
                action = Some(PreviewAction::Import);
            }
        });
        if !inline && secondary(ui, w) && footer.blocked.is_none() {
            action = Some(PreviewAction::Import);
        }
        ui.add_space(2.);
        ui.horizontal(|ui| {
            let size = egui::vec2(half, 28.);
            let file_block = footer.file.is_none().then_some("Choose a sample.");
            if button(ui, "Edit…", size, Style::Other, file_block, "Open selected sample in Sample Editor").clicked() && file_block.is_none() {
                action = Some(PreviewAction::EditSample);
            }
            let more = button(ui, "More…", size, Style::Other, None, "More sample actions");
            egui::Popup::menu(&more).show(|ui| {
                if crate::controls::add_enabled(
                    ui,
                    footer.file.is_some() || footer.similar_active,
                    egui::Button::selectable(footer.similar_active, "Find similar sound"),
                )
                .clicked()
                {
                    action = Some(PreviewAction::ToggleSimilar);
                }
                if let Some(fav) = footer.favorite
                    && crate::controls::add_enabled(ui, footer.file.is_some(), egui::Button::selectable(fav, "Favorite")).clicked()
                {
                    action = Some(PreviewAction::ToggleFavorite);
                }
                if batch && ui.selectable_label(footer.auto_fit_pack, "Auto-fit").on_hover_text(crate::browser::facets_ui::AUTO_FIT_TOOLTIP).clicked() {
                    action = Some(PreviewAction::ToggleAutoFitPack);
                }
                if footer.can_delete_mapset
                    && crate::controls::add_enabled(
                        ui,
                        !footer.keysounds,
                        egui::Button::new(RichText::new("Delete").color(crate::schemes::text_on(p.error, p.control))),
                    )
                    .on_hover_text("Delete selected mapset samples after confirmation")
                    .on_disabled_hover_text(crate::browser::KEYSOUNDS_NO_DELETE)
                    .clicked()
                {
                    action = Some(PreviewAction::DeleteMapset);
                }
                for (note, color) in &footer.notes {
                    ui.colored_label(*color, note);
                }
            });
        });
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::media_pool::AudioCodec;

    #[test]
    fn loading_preview_keeps_assign_and_import_in_place() {
        use egui_kittest::{Harness, kittest::Queryable};

        let button_rows = |loading| {
            let harness = Harness::builder().with_context_setup(crate::theme::apply).build_ui(move |ui| {
                let snapshot = MediaPreviewSnapshot {
                    key: "kick.wav".into(),
                    label: "kick.wav".into(),
                    outline: None,
                    wave: None,
                    metadata: None,
                    loading,
                    playing: false,
                    position_ms: 0.,
                    duration_ms: if loading { 0. } else { 420. },
                    error: None,
                };
                let footer = PreviewFooterState {
                    auto_play: false,
                    similar_active: false,
                    selected_count: 2,
                    selected_is_flac: false,
                    file: Some("kick.wav"),
                    short: String::new(),
                    target: Some("Kick".into()),
                    blocked: None,
                    slider: false,
                    secondary: "Add 2 lanes".into(),
                    can_delete_mapset: false,
                    keysounds: false,
                    auto_fit_pack: false,
                    trim_to_attack: false,
                    favorite: None,
                    wave_h: 48.,
                    notes: vec![],
                };
                show(ui, Some(&snapshot), footer);
            });
            ["Assign to Kick", "Add 2 lanes"].map(|label| harness.get_by_label(label).rect().y_range())
        };
        assert_eq!(button_rows(true), button_rows(false));
    }

    #[test]
    fn formats_preview_metadata_for_pcm_and_lossy() {
        let wav = AudioFileMetadata { duration_ms: 420.0, sample_rate: 48_000, channels: 2, bit_depth: Some(24), codec: AudioCodec::Wav };
        assert_eq!(format_preview_meta(420.0, Some(wav)), "0.42s · 48k · 24b");

        let ogg = AudioFileMetadata { duration_ms: 510.0, sample_rate: 44_100, channels: 2, bit_depth: None, codec: AudioCodec::Ogg };
        assert_eq!(format_preview_meta(510.0, Some(ogg)), "0.51s · 44.1k · OGG");
    }
}
