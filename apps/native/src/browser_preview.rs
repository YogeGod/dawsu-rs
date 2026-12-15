//! Docked bottom Previewer card for the Right Zone Media tab (`w4-q1-media-search.png` Option A):
//! Play/Stop button, filename + tabular metadata summary (`0.42s · 48k · 24b`), live 40-bar
//! `SampleOutline` waveform with 60 Hz moving playhead bar, `Auto-play`, `Similar`, `Select`, and
//! `+ Import`.

use crate::browser::outline_bars;
use crate::browser_table::format_compact_duration;
use dawsu_application::media_pool::{AudioFileMetadata, FLAC_IMPORT_NOTICE};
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
    pub has_selection: bool,
    pub selected_count: usize,
    pub selected_is_flac: bool,
    pub can_select: bool,
    pub select_tooltip: &'a str,
    pub can_import: bool,
    pub import_tooltip: &'a str,
    /// True ONLY when browsing the open mapset folder with at least one sample selected.
    pub can_delete_mapset: bool,
    pub auto_fit_pack: bool,
    pub trim_to_attack: bool,
    /// The selection's star: `None` while favorites cannot change (tags file not read yet).
    pub favorite: Option<bool>,
    /// Waveform height: 36 docked, taller in the window.
    pub wave_h: f32,
    /// The waveform's color (the sample's role).
    pub wave_color: Color32,
    /// The pack credit line and how sure the role is, under the name.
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

/// Renders the docked bottom Previewer card and returns any user action triggered this frame.
pub fn show(ui: &mut egui::Ui, snapshot: Option<&MediaPreviewSnapshot>, footer: PreviewFooterState<'_>) -> Option<PreviewAction> {
    let p = crate::theme::palette();
    let mut action = None;

    egui::Frame::new().fill(p.chrome).stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(crate::theme::RADIUS_PANEL)).inner_margin(egui::Margin::same(8)).show(
        ui,
        // Top to bottom even inside the side panel's bottom-up layout: name, notes, waveform,
        // switches, actions.
        |ui| ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            let playing = snapshot.is_some_and(|s| s.playing);
            let loading = snapshot.is_some_and(|s| s.loading);

            // Header row: Play/Stop square button + filename + right-aligned tabular metadata
            ui.horizontal(|ui| {
                let (icon_name, btn_fill, btn_ink, tip) =
                    if playing { ("Square", p.accent, p.accent_ink, "Stop preview") } else { ("Play", p.control, p.text, "Play preview") };
                let play_enabled = snapshot.is_some_and(|s| !s.loading && s.duration_ms > 0.0);
                let play_resp = ui
                    .add_enabled_ui(play_enabled, |ui| {
                        crate::chrome::icon_button(ui, icon_name, egui::vec2(24.0, 24.0), 13.0, btn_fill, p.hover, false, btn_ink)
                    })
                    .inner;
                play_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, play_enabled, if playing { "Stop" } else { "Play" }));
                if play_resp.on_hover_text(tip).clicked() {
                    action = Some(PreviewAction::TogglePlay);
                }

                let meta_text = snapshot.map(|s| format_preview_meta(s.duration_ms, s.metadata)).unwrap_or_default();
                let meta_galley = ui.painter().layout_no_wrap(meta_text.clone(), FontId::monospace(10.5), p.muted);
                let meta_w = if meta_text.is_empty() { 0.0 } else { meta_galley.size().x + 6.0 };
                let name_w = (ui.available_width() - meta_w).max(40.0);
                let title = snapshot.map_or("Select a sample to preview", |s| s.label.as_str());
                let mut job = egui::text::LayoutJob::simple_singleline(
                    title.to_string(),
                    crate::theme::semibold(11.5),
                    if snapshot.is_some() { p.text } else { p.muted },
                );
                job.wrap = egui::text::TextWrapping::truncate_at_width(name_w);
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                let (name_rect, _) = ui.allocate_exact_size(egui::vec2(name_w, 20.0), Sense::hover());
                ui.painter().galley(egui::pos2(name_rect.left(), name_rect.center().y - galley.size().y * 0.5), galley, p.text);
                if !meta_text.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(meta_text).font(FontId::monospace(10.5)).color(p.muted));
                    });
                }
            });

            for (note, color) in &footer.notes {
                let mut job = egui::text::LayoutJob::simple_singleline(note.clone(), FontId::proportional(10.5), *color);
                job.wrap = egui::text::TextWrapping::truncate_at_width(ui.available_width());
                let g = ui.fonts_mut(|f| f.layout_job(job));
                let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), g.size().y), Sense::hover());
                ui.painter().galley(r.min, g, *color);
            }

            // Waveform well: the Cubase-style waveform (min/max + RMS per pixel) + moving playhead
            let (wave_rect, wave_resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), footer.wave_h), Sense::click());
            ui.painter().rect(wave_rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.panel, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
            let inner = wave_rect.shrink2(egui::vec2(6.0, 4.0));
            if let Some(err) = snapshot.and_then(|s| s.error.as_deref()) {
                let mut job = egui::text::LayoutJob::simple_singleline(err.to_string(), FontId::proportional(10.5), p.error);
                job.wrap = egui::text::TextWrapping::truncate_at_width(inner.width().max(20.0));
                let g = ui.fonts_mut(|f| f.layout_job(job));
                ui.painter().galley(egui::pos2(inner.left(), inner.center().y - g.size().y * 0.5), g, p.error);
            } else if loading {
                let g = ui.painter().layout_no_wrap("Loading waveform…".into(), FontId::proportional(10.5), p.muted);
                ui.painter().galley(egui::pos2(inner.center().x - g.size().x * 0.5, inner.center().y - g.size().y * 0.5), g, p.muted);
            } else if let Some(wave) = snapshot.and_then(|s| s.wave.as_ref()) {
                let snap = snapshot.expect("wave comes from the snapshot");
                crate::browser::wave_paint::paint_wave(ui.painter(), inner, &wave.wave, footer.wave_color, 1.0);
                crate::browser::wave_paint::paint_attack(ui.painter(), inner, wave.attack, snap.duration_ms as f32);
                if snap.playing && snap.duration_ms > 0.0 {
                    let px = inner.left() + inner.width() * (snap.position_ms / snap.duration_ms).clamp(0.0, 1.0) as f32;
                    ui.painter().line_segment([egui::pos2(px, wave_rect.top() + 3.0), egui::pos2(px, wave_rect.bottom() - 3.0)], Stroke::new(1.5, Color32::WHITE));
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
                    for (x, y, width, height) in bars {
                        let min_x = inner.left() + (x * step_w) as f32;
                        let bar_w = ((width * step_w) as f32).max(1.5);
                        let min_y = inner.top() + (y * h) as f32;
                        let bar_h = ((height * h) as f32).max(2.0);
                        let bar_rect = egui::Rect::from_min_size(egui::pos2(min_x, min_y), egui::vec2(bar_w, bar_h));
                        let color = match playhead_x {
                            Some(px) if bar_rect.center().x <= px => p.accent,
                            Some(_) => Color32::from_rgba_unmultiplied(p.muted.r(), p.muted.g(), p.muted.b(), 140),
                            None => Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 185),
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

            // Footer row: Auto-play, Similar, Start at hit and the star
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (auto_fill, auto_ink, auto_stroke) = if footer.auto_play {
                    (p.selected, p.accent_text_on(p.selected), Stroke::new(1.0, p.accent))
                } else {
                    (p.control, p.secondary, Stroke::new(1.0, p.border))
                };
                let auto_btn = ui.add(
                    egui::Button::new(RichText::new("Auto-play").size(11.0).color(auto_ink))
                        .fill(auto_fill)
                        .stroke(auto_stroke)
                        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                        .min_size(egui::vec2(0.0, 24.0)),
                );
                if auto_btn.on_hover_text("Automatically preview samples on click or arrow navigation").clicked() {
                    action = Some(PreviewAction::ToggleAutoPlay);
                }

                let sim_fill = if footer.similar_active { p.accent } else { p.control };
                let sim_ink = if footer.similar_active { p.accent_ink } else { p.secondary };
                let sim_resp = ui
                    .add_enabled_ui(footer.has_selection, |ui| {
                        crate::chrome::icon_button(ui, "ScanEye", egui::vec2(24.0, 24.0), 13.0, sim_fill, p.hover, false, sim_ink)
                    })
                    .inner;
                sim_resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, footer.has_selection, footer.similar_active, "Find similar sound"));
                if sim_resp.on_hover_text("Find acoustically similar samples").clicked() {
                    action = Some(PreviewAction::ToggleSimilar);
                }

                let (t_fill, t_ink, t_stroke) = if footer.trim_to_attack {
                    (p.selected, p.accent_text_on(p.selected), Stroke::new(1.0, p.accent))
                } else {
                    (p.control, p.secondary, Stroke::new(1.0, p.border))
                };
                let trim = ui.add(
                    egui::Button::new(RichText::new("Start at hit").size(11.0).color(t_ink))
                        .fill(t_fill)
                        .stroke(t_stroke)
                        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                        .min_size(egui::vec2(0.0, 24.0)),
                );
                trim.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, footer.trim_to_attack, "Start at hit"));
                if trim
                    .on_hover_text("Cut the silence before the hit when a sample goes into the map, so it plays exactly on the beat. Turn off for effect sounds that need their lead-in.")
                    .clicked()
                {
                    action = Some(PreviewAction::ToggleTrimToAttack);
                }
                if let Some(fav) = footer.favorite.filter(|_| footer.has_selection) {
                    let star = ui.add(
                        egui::Button::new(RichText::new(if fav { "★" } else { "☆" }).size(13.0).color(if fav { p.warning } else { p.secondary }))
                            .fill(p.control)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                            .min_size(egui::vec2(24.0, 24.0)),
                    );
                    star.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, fav, "Favorite"));
                    if star.on_hover_text("Favorite (F)").clicked() {
                        action = Some(PreviewAction::ToggleFavorite);
                    }
                }

            });
            // Second row: optional Auto-fit toggle on multi-select, plus Edit, Select and Import on
            // the right (the first row is full in the side panel).
            ui.horizontal(|ui| {
                if footer.selected_count > 1 {
                    let mut auto_fit = footer.auto_fit_pack;
                    let cb = ui
                        .checkbox(&mut auto_fit, RichText::new("Auto-fit").size(11.0).color(p.secondary))
                        .on_hover_text(crate::browser::facets_ui::AUTO_FIT_TOOLTIP);
                    if cb.changed() {
                        action = Some(PreviewAction::ToggleAutoFitPack);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let import_fill = if footer.can_import { p.accent } else { p.control };
                    let import_ink = if footer.can_import { p.accent_ink } else { p.disabled };
                    let import_label = if footer.selected_count > 1 { format!("+ Import ({})", footer.selected_count) } else { "+ Import".to_string() };
                    let mut import_btn = ui.add_enabled(
                        footer.can_import,
                        egui::Button::new(RichText::new(import_label).size(11.0).color(import_ink))
                            .fill(import_fill)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                            .min_size(egui::vec2(58.0, 24.0)),
                    );
                    import_btn = if footer.selected_is_flac {
                        import_btn.on_hover_text(FLAC_IMPORT_NOTICE)
                    } else {
                        import_btn.on_hover_text(footer.import_tooltip).on_disabled_hover_text(footer.import_tooltip)
                    };
                    if import_btn.clicked() {
                        action = Some(PreviewAction::Import);
                    }

                    let select_ink = if footer.can_select { p.text } else { p.disabled };
                    let mut select_btn = ui.add_enabled(
                        footer.can_select,
                        egui::Button::new(RichText::new("Select").size(11.0).color(select_ink))
                            .fill(p.control)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                            .min_size(egui::vec2(48.0, 24.0)),
                    );
                    select_btn.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, footer.can_select, "Select sample"));
                    select_btn = if footer.selected_is_flac {
                        select_btn.on_hover_text(FLAC_IMPORT_NOTICE)
                    } else {
                        select_btn.on_hover_text(footer.select_tooltip).on_disabled_hover_text(footer.select_tooltip)
                    };
                    if select_btn.clicked() {
                        action = Some(PreviewAction::Select);
                    }

                    let edit_enabled = footer.has_selection;
                    let edit_ink = if edit_enabled { p.text } else { p.disabled };
                    let edit_btn = ui
                        .add_enabled(
                            edit_enabled,
                            egui::Button::new(RichText::new("Edit…").size(11.0).color(edit_ink))
                                .fill(p.control)
                                .stroke(Stroke::new(1.0, p.border))
                                .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                                .min_size(egui::vec2(42.0, 24.0)),
                        )
                        .on_hover_text("Open selected sample in Sample Editor");
                    if edit_btn.clicked() {
                        action = Some(PreviewAction::EditSample);
                    }

                    if footer.can_delete_mapset {
                        let del_fill = Color32::from_rgba_unmultiplied(p.error.r(), p.error.g(), p.error.b(), 28);
                        let del_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(p.error.r(), p.error.g(), p.error.b(), 120));
                        let del_btn = ui
                            .add(
                                egui::Button::new(RichText::new("Delete").size(11.0).color(p.error))
                                    .fill(del_fill)
                                    .stroke(del_stroke)
                                    .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
                                    .min_size(egui::vec2(46.0, 24.0)),
                            )
                            .on_hover_text("Delete selected sample(s) from mapset folder (backed up to removed-samples)");
                        if del_btn.clicked() {
                            action = Some(PreviewAction::DeleteMapset);
                        }
                    }
                });
            });
        }).inner,
    );

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::media_pool::AudioCodec;

    #[test]
    fn formats_preview_metadata_for_pcm_and_lossy() {
        let wav = AudioFileMetadata { duration_ms: 420.0, sample_rate: 48_000, channels: 2, bit_depth: Some(24), codec: AudioCodec::Wav };
        assert_eq!(format_preview_meta(420.0, Some(wav)), "0.42s · 48k · 24b");

        let ogg = AudioFileMetadata { duration_ms: 510.0, sample_rate: 44_100, channels: 2, bit_depth: None, codec: AudioCodec::Ogg };
        assert_eq!(format_preview_meta(510.0, Some(ogg)), "0.51s · 44.1k · OGG");
    }
}
