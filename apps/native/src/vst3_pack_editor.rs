//! Right-pane Sample Editor and bounded in-memory preview cache for "Make hitsound pack from kit"
//! (`vst3_pack_dialog.rs`). All DSP shaping lives in `dawsu_application::bounce_plan::vst3_pack`;
//! this module only caches raw renders, formats meters, and paints controls.

use dawsu_application::bounce_plan::vst3_pack::{
    self, FADE_IN_MAX_MS, FADE_OUT_MAX_MS, GAIN_DB_MAX, GAIN_DB_MIN, MAX_LENGTH_MAX_MS, MAX_LENGTH_MIN_MS, PACK_SAMPLE_RATE, PackExportSettings, PackFile,
    PackNormalizeMode, PackPreviewClip, PackRow, PackSampleSettings, START_OFFSET_MAX_MS,
};
use eframe::egui::{self, Color32, CornerRadius, FontId, RichText, Sense, Stroke};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

const MAX_CACHED_RAW_RENDERS: usize = 16;

#[derive(Debug, Clone)]
struct RawCacheEntry {
    file_name: String,
    render_signature: Vec<(u8, u8, u8)>,
    raw_layers: Vec<Vec<f32>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ShapedCacheKey {
    file_name: String,
    render_signature: Vec<(u8, u8, u8)>,
    layer_gains_bits: Vec<u32>,
    settings: PackSampleSettings,
    normalize_mode: PackNormalizeMode,
    target_peak_bits: u32,
    whole_kit_context_hash: u64,
}

/// Bounded in-memory cache of raw VST3 layer renders and the memoized shaped preview clip for the
/// currently selected output file so slider tweaks update waveform + meters in <1 ms on CPU.
#[derive(Default)]
pub struct PreviewCache {
    raw: Vec<RawCacheEntry>,
    shaped: Option<(ShapedCacheKey, PackPreviewClip)>,
    pack_estimate: Option<(u64, u64)>,
}

impl PreviewCache {
    /// Stores raw rendered layer clips for `file_name` (LRU-capped at [`MAX_CACHED_RAW_RENDERS`]).
    pub fn insert(&mut self, file_name: String, render_signature: Vec<(u8, u8, u8)>, raw_layers: Vec<Vec<f32>>) {
        self.raw.retain(|e| e.file_name != file_name);
        if self.raw.len() >= MAX_CACHED_RAW_RENDERS {
            self.raw.remove(0);
        }
        self.raw.push(RawCacheEntry { file_name, render_signature, raw_layers });
        self.shaped = None;
        self.pack_estimate = None;
    }

    /// Whether `file` has an up-to-date raw render matching its current `(channel, note, velocity)` layers.
    pub fn has_fresh(&self, file: &PackFile) -> bool {
        let sig = file.render_signature();
        self.raw.iter().any(|e| e.file_name == file.file_name && e.render_signature == sig)
    }

    /// Whether `file` has any cached raw render (fresh or stale after a velocity/layer edit).
    pub fn has_any(&self, file_name: &str) -> bool {
        self.raw.iter().any(|e| e.file_name == file_name)
    }

    /// How many distinct planned files have fresh raw renders cached.
    pub fn fresh_count_in_plan(&self, plan: &[PackFile]) -> usize {
        plan.iter().filter(|f| self.has_fresh(f)).count()
    }

    /// Returns the shaped preview clip for `file` and whether its cached raw VST3 render is stale
    /// (velocity or layers changed since the last VST3 render). Recomputes on CPU only when DSP
    /// parameters actually change.
    pub fn shaped_for(&mut self, file: &PackFile, live_plan: &[PackFile], export_settings: PackExportSettings) -> Option<(&PackPreviewClip, bool)> {
        let entry_idx = self.raw.iter().position(|e| e.file_name == file.file_name)?;
        let current_sig = file.render_signature();
        let stale = self.raw[entry_idx].render_signature != current_sig;

        let whole_kit_hash = if export_settings.normalize_mode == PackNormalizeMode::WholeKit { whole_kit_context_hash(live_plan, &self.raw) } else { 0 };

        let key = ShapedCacheKey {
            file_name: file.file_name.clone(),
            render_signature: self.raw[entry_idx].render_signature.clone(),
            layer_gains_bits: file.layers.iter().map(|l| l.gain_db.to_bits()).collect(),
            settings: file.settings,
            normalize_mode: export_settings.normalize_mode,
            target_peak_bits: export_settings.target_peak_dbfs.to_bits(),
            whole_kit_context_hash: whole_kit_hash,
        };

        let needs_recompute = self.shaped.as_ref().is_none_or(|(k, _)| *k != key);
        if needs_recompute {
            let entry = &self.raw[entry_idx];
            let effective_file = align_file_to_raw(file, entry.raw_layers.len());
            let clip = if export_settings.normalize_mode == PackNormalizeMode::WholeKit {
                shape_with_cached_kit_context(&effective_file, &entry.raw_layers, live_plan, &self.raw, export_settings)
            } else {
                vst3_pack::shape_file_preview(&effective_file, &entry.raw_layers, PACK_SAMPLE_RATE, export_settings)
            };
            self.shaped = Some((key, clip));
        }

        self.shaped.as_ref().map(|(_, clip)| (clip, stale))
    }

    /// Memoized total 16-bit stereo WAV byte estimate across `live_plan`.
    /// Uses exact trimmed length for files with fresh raw renders and the conservative
    /// `max_length_ms` upper bound for unrendered files, without evicting `self.shaped` or
    /// running per-frame DSP on unchanged 60 Hz frames.
    pub fn estimated_wav_bytes(&mut self, live_plan: &[PackFile], export_settings: PackExportSettings) -> u64 {
        let mut hasher = DefaultHasher::new();
        std::mem::discriminant(&export_settings.normalize_mode).hash(&mut hasher);
        for file in live_plan {
            let sig = file.render_signature();
            file.file_name.hash(&mut hasher);
            sig.hash(&mut hasher);
            file.settings.hash(&mut hasher);
            for l in &file.layers {
                l.gain_db.to_bits().hash(&mut hasher);
            }
            let fresh = self.raw.iter().find(|e| e.file_name == file.file_name && e.render_signature == sig);
            fresh.is_some().hash(&mut hasher);
            if let Some(entry) = fresh {
                entry.raw_layers.len().hash(&mut hasher);
                for layer in &entry.raw_layers {
                    layer.len().hash(&mut hasher);
                }
            }
        }
        let key = hasher.finish();
        if let Some((cached_key, cached_bytes)) = self.pack_estimate
            && cached_key == key
        {
            return cached_bytes;
        }
        let mut total = 0u64;
        for file in live_plan {
            let sig = file.render_signature();
            let file_bytes = if let Some(entry) = self.raw.iter().find(|e| e.file_name == file.file_name && e.render_signature == sig) {
                let eff = align_file_to_raw(file, entry.raw_layers.len());
                let gains: Vec<f32> = if export_settings.normalize_mode == PackNormalizeMode::PerSampleThenGain {
                    let max_db = eff.layers.iter().map(|l| vst3_pack::clamp_gain_db(l.gain_db)).fold(f32::NEG_INFINITY, f32::max);
                    eff.layers.iter().map(|l| vst3_pack::db_to_linear(vst3_pack::clamp_gain_db(l.gain_db) - max_db)).collect()
                } else {
                    eff.layers.iter().map(|l| vst3_pack::db_to_linear(vst3_pack::clamp_gain_db(l.gain_db))).collect()
                };
                let mut clip = vst3_pack::mix_layers(&entry.raw_layers, &gains);
                vst3_pack::apply_envelope_and_trim(&mut clip, PACK_SAMPLE_RATE, eff.settings);
                44u64.saturating_add((clip.len() as u64).saturating_mul(2))
            } else {
                dawsu_application::osz_budget::pack_wav_upper_bound_bytes(&[file.settings.max_length_ms], PACK_SAMPLE_RATE)
            };
            total = total.saturating_add(file_bytes);
        }
        self.pack_estimate = Some((key, total));
        total
    }
}

fn whole_kit_context_hash(live_plan: &[PackFile], raw: &[RawCacheEntry]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for plan_file in live_plan {
        if let Some(entry) = raw.iter().find(|e| e.file_name == plan_file.file_name) {
            plan_file.file_name.hash(&mut hasher);
            entry.render_signature.hash(&mut hasher);
            plan_file.settings.hash(&mut hasher);
            for l in &plan_file.layers {
                l.gain_db.to_bits().hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}

/// Keeps layer metadata length aligned with cached raw layer buffers when a layer was added/removed
/// before clicking Refresh preview.
fn align_file_to_raw(file: &PackFile, raw_count: usize) -> PackFile {
    let mut out = file.clone();
    if out.layers.len() > raw_count {
        out.layers.truncate(raw_count);
        out.names.truncate(raw_count);
    }
    out
}

fn shape_with_cached_kit_context(
    target_file: &PackFile,
    target_raw: &[Vec<f32>],
    live_plan: &[PackFile],
    raw: &[RawCacheEntry],
    export_settings: PackExportSettings,
) -> PackPreviewClip {
    let mut files = vec![target_file.clone()];
    let mut raw_clips = vec![target_raw.to_vec()];
    for other in live_plan {
        if other.file_name == target_file.file_name {
            continue;
        }
        if let Some(entry) = raw.iter().find(|e| e.file_name == other.file_name) {
            files.push(align_file_to_raw(other, entry.raw_layers.len()));
            raw_clips.push(entry.raw_layers.clone());
        }
    }
    let shaped = vst3_pack::shape_pack_clips(&files, &raw_clips, PACK_SAMPLE_RATE, export_settings);
    let silent = shaped.silent_indices.contains(&0);
    let pcm = shaped.clips.into_iter().next().unwrap_or_default();
    let fade_out_ms = target_file.settings.applied_fade_out_ms(shaped.cut_indices.contains(&0));
    vst3_pack::build_preview_clip(pcm, PACK_SAMPLE_RATE, silent, fade_out_ms)
}

/// Actions emitted by the right-pane Sample Editor for the parent dialog to execute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorAction {
    ListenEdited,
    RefreshPreview,
    ApplyTrimToAll,
}

/// Inputs required to paint the right-pane Sample Editor.
pub struct EditorContext<'a> {
    pub row: &'a mut PackRow,
    pub file: &'a PackFile,
    pub live_plan: &'a [PackFile],
    pub settings: &'a mut PackSampleSettings,
    pub export_settings: PackExportSettings,
    pub cache: &'a mut PreviewCache,
    pub can_render_vst: bool,
    pub rendering_this_file: bool,
    pub preview_error: Option<&'a str>,
}

/// Paints the empty/skipped placeholder on the right pane when no active output file is selected.
pub fn show_empty_pane(ui: &mut egui::Ui, message: &str) {
    let p = crate::theme::palette();
    egui::Frame::new()
        .fill(p.chrome)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_PANEL))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("Sample Editor").size(13.0).strong());
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(message).size(11.5).color(p.muted)).wrap());
        });
}

/// Paints the right-pane Sample Editor for the selected instrument row and its target output file.
pub fn show_editor(ui: &mut egui::Ui, ctx: EditorContext<'_>) -> Option<EditorAction> {
    let p = crate::theme::palette();
    let mut action = None;

    let EditorContext { row, file, live_plan, settings, export_settings, cache, can_render_vst, rendering_this_file, preview_error } = ctx;

    let has_any_cached = cache.has_any(&file.file_name);
    let has_fresh_cached = cache.has_fresh(file);
    let cached_kit_count = cache.fresh_count_in_plan(live_plan);
    let total_kit_count = live_plan.len();

    egui::Frame::new()
        .fill(p.chrome)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_PANEL))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;

            // Header: instrument name + target osu! file name
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&row.name).size(13.0).strong());
                ui.label(RichText::new("→").size(11.5).color(p.muted));
                ui.label(RichText::new(&file.file_name).font(FontId::monospace(11.5)).color(p.accent_text_on(p.chrome)));
            });

            if file.names.len() > 1 {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("Layered ({} instruments): {}", file.names.len(), file.names.join(" + "))).size(11.0).color(p.secondary),
                    )
                    .wrap(),
                );
            }

            // Waveform preview canvas + meters
            let shaped_view = cache.shaped_for(file, live_plan, export_settings);
            paint_waveform_well(ui, shaped_view.map(|(clip, _)| clip), *settings, rendering_this_file, preview_error);

            if let Some((clip, stale)) = shaped_view {
                let meta = format!("Duration: {} ms  ·  Peak: {}  ·  RMS: {}", clip.duration_ms, format_dbfs(clip.peak_dbfs), format_dbfs(clip.rms_dbfs));
                ui.label(RichText::new(meta).font(FontId::monospace(10.5)).color(p.secondary));
                if clip.silent {
                    ui.label(RichText::new("Shaped sample is silent. Reduce Start offset or raise Gain.").size(10.5).color(p.error));
                } else if stale {
                    ui.label(RichText::new("Velocity or layers changed. Click Refresh preview to re-render.").size(10.5).color(p.warning));
                } else if export_settings.normalize_mode == PackNormalizeMode::WholeKit && cached_kit_count < total_kit_count {
                    ui.label(RichText::new("Whole-kit ceiling balances across all kit files at export.").size(10.5).color(p.muted));
                }
            }

            // Audition & refresh buttons
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let can_listen_edited = can_render_vst || has_fresh_cached;
                let listen_btn = ui
                    .add_enabled(can_listen_edited, egui::Button::new("Listen (edited)"))
                    .on_hover_text("Play the shaped output file with Gain, Trim, Fade, and Normalization applied")
                    .on_disabled_hover_text("Load a Drum VST3 instrument to render an edited preview");
                if listen_btn.clicked() {
                    action = Some(EditorAction::ListenEdited);
                }

                let refresh_label = if has_any_cached { "Refresh preview" } else { "Render preview" };
                let refresh_btn = ui
                    .add_enabled(can_render_vst, egui::Button::new(refresh_label))
                    .on_hover_text("Render this sample offline from the loaded Drum VST3")
                    .on_disabled_hover_text("Load a Drum VST3 instrument to render preview");
                if refresh_btn.clicked() {
                    action = Some(EditorAction::RefreshPreview);
                }
            });

            ui.separator();

            // Per-instrument gain (before layering)
            ui.horizontal(|ui| {
                ui.label(RichText::new("Instrument gain").size(11.5).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("Reset 0 dB").size(10.5))).clicked() {
                        row.gain_db = 0.0;
                    }
                });
            });
            ui.horizontal(|ui| {
                let lbl = ui.label(RichText::new("Gain (dB)").size(11.0).color(p.muted));
                ui.add(egui::Slider::new(&mut row.gain_db, GAIN_DB_MIN..=GAIN_DB_MAX).suffix(" dB").fixed_decimals(1).clamping(egui::SliderClamping::Always))
                    .labelled_by(lbl.id);
            });
            if file.names.len() > 1 {
                ui.label(RichText::new(format!("Applies to {} before mixing with other layers.", row.name)).size(10.5).color(p.muted));
            }

            ui.separator();

            // Shared envelope & trim (per output file)
            ui.horizontal(|ui| {
                ui.label(RichText::new("Envelope & trim").size(11.5).strong());
                if file.names.len() > 1 {
                    ui.label(RichText::new("(shared across layers)").size(10.5).color(p.muted));
                }
            });

            ui.checkbox(&mut settings.auto_trim_silence, "Auto-trim leading silence")
                .on_hover_text("Trim leading silence below -60 dBFS before applying Start offset");

            egui::Grid::new("vst3-pack-editor-trim").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
                let offset_id = ui.label(RichText::new("Start offset (ms)").size(11.0).color(p.muted)).id;
                ui.add(egui::Slider::new(&mut settings.start_offset_ms, 0..=START_OFFSET_MAX_MS).suffix(" ms").clamping(egui::SliderClamping::Always))
                    .labelled_by(offset_id);
                ui.end_row();

                let max_len_id = ui.label(RichText::new("Max length (ms)").size(11.0).color(p.muted)).id;
                ui.add(
                    egui::Slider::new(&mut settings.max_length_ms, MAX_LENGTH_MIN_MS..=MAX_LENGTH_MAX_MS).suffix(" ms").clamping(egui::SliderClamping::Always),
                )
                .labelled_by(max_len_id);
                ui.end_row();

                let fade_in_id = ui.label(RichText::new("Fade-in (ms)").size(11.0).color(p.muted)).id;
                ui.add(egui::Slider::new(&mut settings.fade_in_ms, 0..=FADE_IN_MAX_MS).suffix(" ms").clamping(egui::SliderClamping::Always))
                    .labelled_by(fade_in_id);
                ui.end_row();

                let fade_out_id = ui.label(RichText::new("Fade-out (ms)").size(11.0).color(p.muted)).id;
                ui.add(egui::Slider::new(&mut settings.fade_out_ms, 0..=FADE_OUT_MAX_MS).suffix(" ms").clamping(egui::SliderClamping::Always))
                    .labelled_by(fade_out_id);
                ui.end_row();
            });

            ui.collapsing("EQ and compression", |ui| {
                ui.small("Applied to this file’s preview and exported WAV before normalization.");
                for (band, gain) in ["100 Hz", "500 Hz", "2.5 kHz", "8 kHz"].into_iter().zip(&mut settings.eq_db) {
                    ui.add(egui::Slider::new(gain, -12..=12).text(band).suffix(" dB"));
                }
                ui.checkbox(&mut settings.compressor, "Compressor (−12 dB, 4:1)");
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if ui.button("Apply trim & fade to all").on_hover_text("Copy these trim, length, and fade settings to every output file in this pack").clicked()
                {
                    action = Some(EditorAction::ApplyTrimToAll);
                }
                if ui.button("Reset defaults").on_hover_text("Reset trim, fades, EQ and compression for this file").clicked() {
                    *settings = PackSampleSettings::default();
                }
            });
        });

    action
}

fn format_dbfs(dbfs: f32) -> String {
    if dbfs.is_finite() { format!("{dbfs:.1} dBFS") } else { "-inf dBFS".to_owned() }
}

fn paint_waveform_well(ui: &mut egui::Ui, clip: Option<&PackPreviewClip>, settings: PackSampleSettings, rendering: bool, preview_error: Option<&str>) {
    let p = crate::theme::palette();
    let width = ui.available_width().max(120.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 72.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect(rect, CornerRadius::same(crate::theme::RADIUS_SMALL), p.panel, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    let inner = rect.shrink2(egui::vec2(6.0, 6.0));
    painter.line_segment([egui::pos2(inner.left(), inner.center().y), egui::pos2(inner.right(), inner.center().y)], Stroke::new(1.0, p.border));

    if rendering {
        let g = painter.layout_no_wrap("Rendering VST3 preview…".into(), FontId::proportional(11.0), p.muted);
        painter.galley(egui::pos2(inner.center().x - g.size().x * 0.5, inner.center().y - g.size().y * 0.5), g, p.muted);
        return;
    }

    if let Some(err) = preview_error {
        let mut job = egui::text::LayoutJob::simple(err.to_owned(), FontId::proportional(10.5), p.error, inner.width().max(40.0));
        job.wrap.max_rows = 3;
        let g = ui.fonts_mut(|f| f.layout_job(job));
        painter.galley(egui::pos2(inner.left(), inner.center().y - g.size().y * 0.5), g, p.error);
        return;
    }

    let Some(clip) = clip else {
        let g = painter.layout(
            "Click Render preview or Listen (edited) to inspect waveform".to_owned(),
            FontId::proportional(10.5),
            p.muted,
            inner.width().max(40.0),
        );
        painter.galley(egui::pos2(inner.center().x - g.size().x * 0.5, inner.center().y - g.size().y * 0.5), g, p.muted);
        return;
    };

    let bars = &clip.waveform_peaks;
    if !bars.is_empty() {
        let step = inner.width() / bars.len() as f32;
        let bar_w = (step * 0.72).max(1.5);
        let half_h = inner.height() * 0.5;
        let mid_y = inner.center().y;
        let normal_col = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 210);
        let hot_col = p.warning;
        for (i, &peak) in bars.iter().enumerate() {
            let amp = if peak.is_finite() { peak.clamp(0.0, 1.0) } else { 0.0 };
            let h = (amp * half_h).max(1.0);
            let x = inner.left() + i as f32 * step + (step - bar_w) * 0.5;
            let bar_rect = egui::Rect::from_min_max(egui::pos2(x, mid_y - h), egui::pos2(x + bar_w, mid_y + h));
            let color = if amp >= 0.995 { hot_col } else { normal_col };
            painter.rect_filled(bar_rect, CornerRadius::same(crate::theme::RADIUS_MARK), color);
        }
    }

    // Subtle vertical fade-in / fade-out guide lines when active.
    if clip.duration_ms > 0 {
        let dur = clip.duration_ms as f32;
        let guide = Stroke::new(1.0, Color32::from_rgba_unmultiplied(p.focus.r(), p.focus.g(), p.focus.b(), 150));
        if settings.fade_in_ms > 0 {
            let frac = (settings.fade_in_ms as f32 / dur).clamp(0.0, 1.0);
            let x = inner.left() + inner.width() * frac;
            painter.line_segment([egui::pos2(inner.left(), inner.bottom()), egui::pos2(x, inner.top())], guide);
        }
        if clip.fade_out_ms > 0 {
            let frac = (clip.fade_out_ms as f32 / dur).clamp(0.0, 1.0);
            let x = inner.right() - inner.width() * frac;
            painter.line_segment([egui::pos2(x, inner.top()), egui::pos2(inner.right(), inner.bottom())], guide);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::bounce_plan::vst3_pack::PackLayer;

    fn sample_pack_file(name: &str, note: u8, max_length_ms: u32) -> PackFile {
        PackFile {
            file_name: name.into(),
            slot_key: format!("BeatmapFile|{name}"),
            layers: vec![PackLayer { channel: 9, note, velocity: 100, gain_db: 0.0 }],
            names: vec![name.into()],
            settings: PackSampleSettings { max_length_ms, ..PackSampleSettings::default() },
        }
    }

    #[test]
    fn estimated_wav_bytes_memoizes_and_never_evicts_selected_shaped_clip() {
        let mut cache = PreviewCache::default();
        let kick = sample_pack_file("drum-hitnormal.wav", 36, 1000);
        let snare = sample_pack_file("drum-hitclap.wav", 38, 2000);
        let hat = sample_pack_file("drum-hitwhistle.wav", 42, 500);
        let plan = vec![kick.clone(), snare.clone(), hat.clone()];
        let export = PackExportSettings { normalize_mode: PackNormalizeMode::WholeKit, ..PackExportSettings::default() };

        // Cache fresh renders for kick (0.5 s = 22,050 frames = 44,100 stereo f32) and snare (0.25 s).
        cache.insert(kick.file_name.clone(), kick.render_signature(), vec![vec![0.5f32; 44_100]]);
        cache.insert(snare.file_name.clone(), snare.render_signature(), vec![vec![0.25f32; 22_050]]);

        // Populate `self.shaped` for kick (as the Sample Editor pane does).
        assert!(cache.shaped_for(&kick, &plan, export).is_some());
        let expected_kick = 44 + 44_100 * 2;
        let expected_snare = 44 + 22_050 * 2;
        let expected_hat = dawsu_application::osz_budget::pack_wav_upper_bound_bytes(&[500], PACK_SAMPLE_RATE);

        let est = cache.estimated_wav_bytes(&plan, export);
        assert_eq!(est, expected_kick + expected_snare + expected_hat);
        // `self.shaped` MUST remain cached on kick (never evicted by multi-file estimation).
        assert_eq!(cache.shaped.as_ref().map(|(k, _)| k.file_name.as_str()), Some("drum-hitnormal.wav"));
        // Calling again hits memoized estimate cleanly.
        assert_eq!(cache.estimated_wav_bytes(&plan, export), est);
    }
}
