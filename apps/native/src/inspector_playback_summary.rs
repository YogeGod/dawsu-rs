//! Compact Inspector summary helpers extracted from `inspector_selection.rs` and `inspector.rs`
//! (keeping both well within the workspace LOC cap):
//! - "What plays here?" resolved playback summary card for the selected moment.
//! - Difficulty tab 1-click "Mute empty slider ends" action (wired in Task 4).

use dawsu_application::selection::{MomentPlaybackSummary, ResolvedSoundSummary, SoundOrigin};
use dawsu_application::{Application, ViewStateToken};
use eframe::egui::{self, CornerRadius, RichText, Stroke};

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
        "Not used on [Hitsounds] difficulties — mute slider ends in Export… or on a playable difficulty."
    } else if !ready {
        "Unavailable while busy or in Keysounds mode."
    } else {
        "No unmuted empty slider ends (>= 0.5 beats) found in this difficulty."
    };
    let resp = ui
        .add_enabled(enabled, egui::Button::new(label))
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

/// Renders the compact read-only "What plays here?" card in the Selection Inspector.
/// Reuses the Selection section's inline Audition button rather than adding a duplicate Play button.
pub fn show_playback_summary(ui: &mut egui::Ui, summary: &MomentPlaybackSummary) {
    let p = crate::theme::palette();
    egui::Frame::new()
        .fill(p.chrome)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(crate::theme::RADIUS_SMALL))
        .inner_margin(egui::Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.set_width((ui.available_width()).max(120.0));
            ui.spacing_mut().item_spacing.y = 1.0;
            let header = if summary.extra_moments > 0 { format!("What plays here (+{} more)", summary.extra_moments) } else { "What plays here".into() };
            ui.label(RichText::new(header).size(10.0).color(p.muted));

            if summary.sounds.is_empty() {
                ui.label(RichText::new("No audible hits at this moment").size(11.0).color(p.secondary));
            } else {
                let full_tip = format_summary_line(summary);
                let visible = summary.sounds.len().min(2);
                for sound in &summary.sounds[..visible] {
                    let text = format_sound_line(sound);
                    let colour = if sound.muted_by_mixer { p.muted } else { p.text };
                    ui.add(egui::Label::new(RichText::new(&text).size(11.0).color(colour)).truncate()).on_hover_text(&full_tip);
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
            set_merge_note: Some("Mixed sample sets (additions) — needs mix on Save".into()),
        };
        let one_line = format_summary_line(&summary);
        assert!(one_line.contains("kick.wav · 95% · muted"));
        assert!(one_line.contains("(+2 more sounds)"));
        assert!(one_line.contains("(+3 more)"));
    }
}
