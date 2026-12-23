//! Compact Inspector summary helpers extracted from `inspector_selection.rs` and `inspector.rs`
//! (keeping both well within the workspace LOC cap):
//! - "What plays here?" resolved playback summary card for the selected moment.
//! - Difficulty tab 1-click "Mute empty slider ends" action (wired in Task 4).

use dawsu_application::selection::{MomentPlaybackSummary, ResolvedSoundSummary, SoundOrigin};
use dawsu_application::{Application, ViewStateToken};
use eframe::egui::{self, RichText};

/// Caches the open difficulty's unmuted empty slider-end count per [`ViewStateToken`] so the
/// Difficulty Inspector tab does O(1) work on unchanged 60 Hz frames.
#[derive(Default)]
pub struct SliderMuteCache {
    token: Option<ViewStateToken>,
    count: usize,
}

impl SliderMuteCache {
    fn count(&mut self, app: &Application) -> usize {
        let tok = app.view_state_token();
        if self.token != Some(tok) {
            self.count = app.count_unmuted_empty_slider_ends();
            self.token = Some(tok);
        }
        self.count
    }
}

/// Renders the Difficulty tab's 1-click "Mute empty slider ends (N)" action.
pub fn show_difficulty_mute_slider_ends(ui: &mut egui::Ui, app: &mut Application, cache: &mut SliderMuteCache, ready: bool) {
    let hs_mode = app.document().is_some_and(|d| d.hs_mode);
    let count = if hs_mode { 0 } else { cache.count(app) };
    let enabled = ready && !hs_mode && count > 0;
    let label = format!("Mute empty slider ends ({count})");
    let why_disabled = if hs_mode {
        "Not used on [Hitsounds] difficulties. Mute slider ends in Export… or on a playable difficulty."
    } else if !ready {
        "Unavailable while busy or in Keysounds mode."
    } else {
        "No unmuted empty slider ends (>= 0.5 beats) found in this difficulty."
    };
    let resp = crate::controls::add_enabled(ui, enabled, egui::Button::new(label))
        .on_hover_text("Set unaccented slider ends (>= 0.5 beats) to 5% volume in one Undo step. Accented ends are kept.")
        .on_disabled_hover_text(why_disabled);
    if resp.clicked() {
        match app.mute_empty_slider_ends() {
            Ok(n) if n > 0 => {
                cache.token = None;
                let noun = if n == 1 { "empty slider end" } else { "empty slider ends" };
                crate::toasts::show(crate::toasts::Input {
                    tone: "success",
                    title: format!("Muted {n} {noun}"),
                    body: "Set to 5% volume · press Ctrl+Z to undo".into(),
                    ..Default::default()
                });
            }
            Ok(_) => {
                cache.token = None;
            }
            Err(error) => app.set_error(Some(error)),
        }
    }
}

/// Formats one resolved sound line in plain osu! mapper language.
pub fn format_sound_line(sound: &ResolvedSoundSummary) -> String {
    let origin = match sound.origin {
        SoundOrigin::Custom => "",
        SoundOrigin::Skin => " (skin)",
        SoundOrigin::AutoFallback => " (skin fallback)",
    };
    let mut line = format!("{}{origin} · {}%", sound.name, sound.volume);
    if sound.muted_by_mixer {
        line.push_str(" · muted");
    }
    if let Some(note) = sound.vst_note {
        line = format!("In osu!: {line} · Live: VST3 note {note}");
    }
    line
}

/// Formats the concise 1-line summary header for "What plays here?".
pub fn format_summary_line(summary: &MomentPlaybackSummary) -> String {
    if summary.sounds.is_empty() {
        return "Plays: (silent)".into();
    }
    let parts: Vec<String> = summary.sounds.iter().map(format_sound_line).collect();
    let mut text = format!("Plays: {}", parts.join(", "));
    if summary.overflow_count > 0 {
        text.push_str(&format!(" (+{} more sounds)", summary.overflow_count));
    }
    if summary.extra_moments > 0 {
        text.push_str(&format!(" (+{} more)", summary.extra_moments));
    }
    text
}

/// Use the same names as the timeline for standard samples. Leave named files intact.
fn layer_name(file: &str) -> String {
    let Some((stem, ext)) = file.rsplit_once('.') else { return file.into() };
    if !matches!(ext, "wav" | "ogg" | "mp3") {
        return file.into();
    }
    let family = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let Some((set, _)) = family.split_once('-') else { return file.into() };
    if !matches!(set, "normal" | "soft" | "drum") {
        return file.into();
    }
    let index = stem.strip_prefix(family).and_then(|n| n.parse().ok());
    let lane = crate::lanes::lane_sound(file, Some(set), index, Some(family));
    if set == "normal" || lane.name == file { lane.name } else { format!("{} · {}", lane.name, lane.set) }
}

fn layer_row(ui: &mut egui::Ui, sound: &ResolvedSoundSummary, tip: &str) {
    let p = crate::theme::palette();
    let height = if ui.ctx().content_rect().height() < 740. {
        17.
    } else if crate::inspector_chrome::roomy(ui) {
        30.
    } else {
        23.
    };
    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format_sound_line(sound)));
    response.on_hover_text(tip);
    let value = if sound.muted_by_mixer { "Muted".to_owned() } else { format!("{}%", sound.volume) };
    let value_rect = ui.painter().text(rect.right_center(), egui::Align2::RIGHT_CENTER, value, egui::FontId::monospace(11.5), p.secondary);
    let name = layer_name(&sound.name);
    let label = match (sound.vst_note, sound.origin) {
        (Some(note), _) => format!("VST {note} · {name}"),
        (_, SoundOrigin::Skin) => format!("Skin · {name}"),
        (_, SoundOrigin::AutoFallback) => format!("Skin fallback · {name}"),
        _ => name,
    };
    let ink = if sound.muted_by_mixer { p.muted } else { p.text };
    let mut job = egui::text::LayoutJob::simple_singleline(label, crate::theme::medium(12.5), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((value_rect.left() - rect.left() - 25.).max(1.));
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let (icon, tint) = if sound.muted_by_mixer {
        ("VolumeX", p.muted)
    } else if sound.origin == SoundOrigin::AutoFallback {
        ("LayerWave", p.warning)
    } else {
        ("LayerWave", p.accent_text())
    };
    crate::chrome::draw(ui, icon, rect.left_center() + egui::vec2(7., 0.), 14., tint);
    ui.painter().galley(rect.left_center() + egui::vec2(20., -galley.size().y / 2.), galley, ink);
}

/// Renders the compact read-only "What plays here?" card in the Selection Inspector.
/// Reuses the Selection section's inline Audition button rather than adding a duplicate Play button.
pub fn show_playback_summary(ui: &mut egui::Ui, summary: &MomentPlaybackSummary) {
    let p = crate::theme::palette();
    if crate::inspector_chrome::roomy(ui) {
        ui.add_space(9.);
    }
    egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 3)).show(ui, |ui| {
        ui.set_width((ui.available_width()).max(120.0));
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.horizontal(|ui| {
            ui.label(RichText::new("What plays here").font(crate::theme::semibold(12.5)).color(p.text));
            if summary.extra_moments > 0 {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(format!("1 of {}", summary.extra_moments + 1)).size(11.).color(p.secondary));
                });
            }
        });

        if summary.sounds.is_empty() {
            ui.label(RichText::new("No audible hits at this moment").size(11.0).color(p.secondary));
        } else {
            let full_tip = format_summary_line(summary);
            let visible = summary.sounds.len().min(2);
            for sound in &summary.sounds[..visible] {
                layer_row(ui, sound, &full_tip);
            }
            let hidden = summary.overflow_count + summary.sounds.len().saturating_sub(visible);
            if hidden > 0 {
                ui.label(RichText::new(format!("+{hidden} more sounds")).size(10.0).color(p.muted)).on_hover_text(&full_tip);
            }
        }
        if let Some(note) = &summary.set_merge_note {
            ui.label(RichText::new(note).size(10.5).color(p.warning));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn design_c_layer_names_keep_the_index_and_distinguish_custom_audio() {
        assert_eq!(layer_name("normal-hitnormal20.wav"), "Normal 20");
        assert_eq!(layer_name("normal-hitfinish20.wav"), "Finish 20");
        assert_eq!(layer_name("soft-hitclap3.ogg"), "Clap 3 · Soft");
        assert_eq!(layer_name("拍手 21.wav"), "拍手 21.wav");
        assert_eq!(layer_name("normal-drums21.wav"), "normal-drums21.wav");
    }

    #[test]
    fn formats_skin_custom_vst3_and_multi_moment_summaries_clearly() {
        let skin = ResolvedSoundSummary { name: "drum-hitnormal.wav".into(), origin: SoundOrigin::Skin, volume: 80, muted_by_mixer: false, vst_note: Some(36) };
        let line = format_sound_line(&skin);
        assert!(line.contains("In osu!: drum-hitnormal.wav (skin) · 80%"), "{line}");
        assert!(line.contains("Live: VST3 note 36"), "{line}");

        let custom = ResolvedSoundSummary { name: "kick.wav".into(), origin: SoundOrigin::Custom, volume: 95, muted_by_mixer: true, vst_note: None };
        assert_eq!(format_sound_line(&custom), "kick.wav · 95% · muted");

        let summary = MomentPlaybackSummary {
            time_ms: 1000,
            sounds: vec![custom],
            overflow_count: 2,
            extra_moments: 3,
            set_merge_note: Some("Mixed sample sets (additions): needs mix on Save".into()),
        };
        let one_line = format_summary_line(&summary);
        assert!(one_line.contains("kick.wav · 95% · muted"));
        assert!(one_line.contains("(+2 more sounds)"));
        assert!(one_line.contains("(+3 more)"));
    }
}
