//! The Export window's settings, on the side (owner, 2026-12-22). Every option keeps its place in
//! [`Choices`]; only its words are plainer.

use super::{Choices, DIVISOR_PRESETS, divisor_preset, match_within_valid, min_beats_valid};
use dawsu_application::{AdditionOnlyNormal, MixFormat, SingleSampleFormat, TickPolicy};
use dawsu_foundation::{Hitsound, SampleSet};
use dawsu_hitsounding::copy::FallbackSound;
use eframe::egui::{self, Align, Layout, RichText, vec2};

pub(super) const WIDTH: f32 = 330.0;
const ROW_H: f32 = 26.0;

fn file_type(format: MixFormat) -> &'static str {
    match format {
        MixFormat::Wav16 => "WAV 16-bit",
        MixFormat::Wav32f => "WAV 32-bit float",
        MixFormat::OggVorbis => "OGG",
    }
}

/// What plays under a hit without a hitnormal while Silent hitnormals is off.
fn under_it(policy: AdditionOnlyNormal) -> &'static str {
    match policy {
        // The choice kept from when Silent was one of these means the usual one here.
        AdditionOnlyNormal::Difficulty | AdditionOnlyNormal::Silent => "The map's hitnormal",
        AdditionOnlyNormal::AdditionsSet => "The addition's hitnormal",
        AdditionOnlyNormal::SkinNormal => "Skin, normal set",
        AdditionOnlyNormal::SkinSoft => "Skin, soft set",
        AdditionOnlyNormal::SkinDrum => "Skin, drum set",
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    let p = crate::theme::palette();
    ui.add_space(6.0);
    ui.label(RichText::new(title).size(13.0).family(crate::theme::semi_family()).color(p.accent_text_on(p.chrome)));
}

/// A label on the left and its control on the right.
fn row<R>(ui: &mut egui::Ui, label: &str, tip: &str, control: impl FnOnce(&mut egui::Ui, egui::Id) -> R) -> R {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), ROW_H), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_height(ROW_H);
        let text = ui.label(RichText::new(label).size(12.5));
        let id = text.id;
        if !tip.is_empty() {
            text.on_hover_text(tip);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| control(ui, id)).inner
    })
    .inner
}

fn switch(ui: &mut egui::Ui, label: &str, tip: &str, on: &mut bool) -> bool {
    row(ui, label, tip, |ui, id| {
        let flipped = crate::chrome::switch(ui, *on).labelled_by(id).clicked();
        *on ^= flipped;
        flipped
    })
}

/// A switch for something that works on the whole map: off and locked while only the cycle range is
/// exported. Its own state stays.
fn whole_song_switch(ui: &mut egui::Ui, cycle: bool, label: &str, tip: &str, on: &mut bool) -> bool {
    if !cycle {
        return switch(ui, label, tip, on);
    }
    crate::controls::enabled_ui(ui, false, |ui| switch(ui, label, tip, &mut false));
    false
}

fn choice<T: Copy + PartialEq>(ui: &mut egui::Ui, salt: &str, label: &str, tip: &str, now: &mut T, items: &[(T, &str)]) {
    row(ui, label, tip, |ui, id| {
        let shown = items.iter().find(|(item, _)| item == now).map_or("", |(_, name)| *name);
        let combo = crate::controls::combo(salt).selected_text(shown).show_ui(ui, |ui| {
            for (item, name) in items {
                ui.selectable_value(now, *item, *name);
            }
        });
        combo.response.labelled_by(id);
    });
}

/// A number, red while it is out of range (a typed value from an older version).
fn number(ui: &mut egui::Ui, id: egui::Id, valid: bool, value: egui::DragValue<'_>) {
    if !valid {
        ui.visuals_mut().override_text_color = Some(crate::theme::palette().error);
    }
    ui.add(value).labelled_by(id);
}

/// Draws the settings. `mute_candidates` is how many slider ends Mute would reach, once a check
/// told it. `by_drum`: that switch is only for the drums picked for this difficulty. Answers with
/// its new state, which belongs to the whole app.
pub(super) fn draw(ui: &mut egui::Ui, c: &mut Choices, mute_candidates: Option<usize>, silent_hitnormals: bool, by_drum: bool) -> Option<bool> {
    ui.spacing_mut().item_spacing.y = 4.0;
    section(ui, "Matching");
    row(ui, crate::hs_labels::MATCH_WITHIN, "How far a hit may be from an object to be copied onto it.", |ui, id| {
        let valid = match_within_valid(c.match_within);
        number(ui, id, valid, egui::DragValue::new(&mut c.match_within).range(0.0..=1000.0).speed(0.5).suffix(" ms"));
    });
    switch(ui, crate::hs_labels::COPY_VOLUMES, "", &mut c.copy_volumes);
    row(ui, crate::hs_labels::TWO_HITS, "When two hits are close enough to the same object.", |ui, id| {
        crate::hs_labels::two_hits(ui, "export-two-hits", &mut c.later_wins).labelled_by(id);
    });

    section(ui, "Objects without a hit");
    without_a_hit(ui, c);
    switch(
        ui,
        crate::hs_labels::EXPORT_MUTE_UNMATCHED,
        "Sets slider ends without a hit to 5% volume. Ends with a hit are never muted.",
        &mut c.slider_end_mute.enabled,
    );
    if c.slider_end_mute.enabled {
        mute_details(ui, c, mute_candidates);
    }

    section(ui, "Sound files");
    let flipped = silent(ui, c, silent_hitnormals, by_drum);
    let types = [MixFormat::Wav16, MixFormat::Wav32f, MixFormat::OggVorbis].map(|format| (format, file_type(format)));
    choice(ui, "export-mix-format", "File type", "For the sample files dawsu! makes.", &mut c.mix_format, &types);
    let mut convert = c.single_format == SingleSampleFormat::MatchMixFormat;
    if switch(ui, "Convert single sounds too", "Off: a sound that needs no mixing keeps its own file type.", &mut convert) {
        c.single_format = if convert { SingleSampleFormat::MatchMixFormat } else { SingleSampleFormat::Source };
    }
    switch(
        ui,
        "Trim and fix samples",
        "Mixes always lose their leading silence, are at least 25 ms long and never clip. On: a hit with one sound gets the same fix instead of a copy of its file.",
        &mut c.auto_fix_staged_mixes,
    );
    let mut ticks = c.tick_policy == TickPolicy::Render;
    if whole_song_switch(
        ui,
        c.cycle,
        "Also use slider ticks",
        "Hits without an object that fall on a slider tick are written as that tick's sound.",
        &mut ticks,
    ) {
        c.tick_policy = if ticks { TickPolicy::Render } else { TickPolicy::Ignore };
    }
    whole_song_switch(ui, c.cycle, "Use the Shared Base volume curve", "", &mut c.apply_volume_envelope);

    section(ui, "Map folder");
    whole_song_switch(
        ui,
        c.cycle,
        "Move old dawsu! files out",
        "Sample files dawsu! made earlier that no difficulty plays any more.",
        &mut c.auto_cleanup_stale,
    );
    whole_song_switch(
        ui,
        c.cycle,
        "Move unused samples out",
        "Also the mapset's own samples that no difficulty plays. They are backed up first.",
        &mut c.take_over_samples,
    );
    switch(ui, "Allow new sample numbers", "Off: Export stops when it needs a sample number the mapset does not have yet.", &mut c.allow_schema_growth);
    flipped
}

fn without_a_hit(ui: &mut egui::Ui, c: &mut Choices) {
    let sets = [(None, "Plain hitnormal"), (Some(SampleSet::Normal), "Normal"), (Some(SampleSet::Soft), "Soft"), (Some(SampleSet::Drum), "Drum")];
    let now = c.fallback_sound.as_ref().map(|sound| sound.set);
    let mut set = now;
    choice(ui, "export-fallback-set", "Sound they get", "Plain hitnormal: they play the map's own hitnormal.", &mut set, &sets);
    if set != now {
        let volume = c.fallback_sound.as_ref().map_or(80, |sound| sound.volume);
        c.fallback_sound = set.map(|set| FallbackSound { set, sound: Hitsound::Normal, volume });
    }
    if let Some(sound) = c.fallback_sound.as_mut() {
        row(ui, "Its volume", "", |ui, id| ui.add(egui::DragValue::new(&mut sound.volume).range(5..=100).suffix(" %")).labelled_by(id));
    }
}

fn mute_details(ui: &mut egui::Ui, c: &mut Choices, candidates: Option<usize>) {
    let mute = &mut c.slider_end_mute;
    ui.indent("export-mute", |ui| {
        row(ui, "Shortest slider", "", |ui, id| {
            let valid = min_beats_valid(mute.min_beats);
            number(ui, id, valid, egui::DragValue::new(&mut mute.min_beats).range(0.0..=64.0).speed(0.05).suffix(" beats"));
        });
        let mut snap = divisor_preset(&mute.divisors);
        let before = snap;
        choice(ui, "export-mute-snap", "Ends on", "", &mut snap, &DIVISOR_PRESETS.map(|(name, _)| (name, name)));
        if snap != before {
            mute.divisors = DIVISOR_PRESETS.iter().find(|(name, _)| *name == snap).map(|(_, divisors)| divisors.to_vec()).unwrap_or_default();
        }
        switch(ui, "Spinner ends too", "", &mut mute.mute_spinner_ends);
        switch(ui, "Only ends without a hit", "", &mut mute.only_unhit);
        if let Some(count) = candidates {
            let ends = if count == 1 { "slider end" } else { "slider ends" };
            ui.label(RichText::new(format!("{count} {ends} without a hit")).size(12.0).color(crate::theme::palette().muted));
        }
    });
}

/// The picks themselves are in Drum sound defaults.
const SILENT_TIP: &str = "Silence the automatic hitnormal for custom hits or the drums you picked. The switch beside Save also changes this for all maps. \
     Choose drums in Drum Map Setup → Drum sound defaults.";

fn silent(ui: &mut egui::Ui, c: &mut Choices, silent_hitnormals: bool, by_drum: bool) -> Option<bool> {
    let mut on = silent_hitnormals;
    // This switch changes Save for every map. Show the current choice for a one-off export.
    let flipped = crate::controls::enabled_ui(ui, !c.cycle, |ui| switch(ui, "Silent hitnormals", SILENT_TIP, &mut on)).inner;
    if !silent_hitnormals || by_drum {
        let choices = [
            AdditionOnlyNormal::Difficulty,
            AdditionOnlyNormal::AdditionsSet,
            AdditionOnlyNormal::SkinNormal,
            AdditionOnlyNormal::SkinSoft,
            AdditionOnlyNormal::SkinDrum,
        ];
        let now = if c.addition_only_normal == AdditionOnlyNormal::Silent { AdditionOnlyNormal::Difficulty } else { c.addition_only_normal };
        let mut chosen = now;
        choice(ui, "export-addition-only", "Plays under them", "", &mut chosen, &choices.map(|policy| (policy, under_it(policy))));
        if chosen != now {
            c.addition_only_normal = chosen;
        }
    }
    flipped.then_some(on)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hs_labels::{COPY_VOLUMES, EXPORT_MUTE_UNMATCHED, LATER_WINS, TWO_HITS};
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    struct Panel {
        choices: Choices,
        silent_hitnormals: bool,
        by_drum: bool,
        flipped: Option<bool>,
    }

    fn panel(choices: Choices, silent_hitnormals: bool) -> Harness<'static, Panel> {
        let theme = |ctx: &egui::Context| crate::theme::apply(ctx);
        let mut harness = Harness::builder().with_size(vec2(WIDTH, 1000.0)).with_context_setup(theme).build_ui_state(
            |ui, panel: &mut Panel| {
                let flipped = draw(ui, &mut panel.choices, Some(3), panel.silent_hitnormals, panel.by_drum);
                panel.flipped = flipped.or(panel.flipped);
            },
            Panel { choices, silent_hitnormals, by_drum: false, flipped: None },
        );
        harness.run();
        harness
    }

    fn changed(from: &Choices, change: fn(&mut Choices)) -> Choices {
        let mut choices = from.clone();
        change(&mut choices);
        choices
    }

    type Change = fn(&mut Choices);

    #[test]
    fn every_switch_changes_its_own_choice() {
        let muted = changed(&Choices::default(), |c| c.slider_end_mute.enabled = true);
        let cases: [(&str, &Choices, Change); 11] = [
            (COPY_VOLUMES, &Choices::default(), |c| c.copy_volumes = false),
            (EXPORT_MUTE_UNMATCHED, &Choices::default(), |c| c.slider_end_mute.enabled = true),
            ("Spinner ends too", &muted, |c| c.slider_end_mute.mute_spinner_ends ^= true),
            ("Only ends without a hit", &muted, |c| c.slider_end_mute.only_unhit ^= true),
            ("Convert single sounds too", &Choices::default(), |c| c.single_format = SingleSampleFormat::MatchMixFormat),
            ("Trim and fix samples", &Choices::default(), |c| c.auto_fix_staged_mixes = true),
            ("Also use slider ticks", &Choices::default(), |c| c.tick_policy = TickPolicy::Render),
            ("Use the Shared Base volume curve", &Choices::default(), |c| c.apply_volume_envelope = false),
            ("Move old dawsu! files out", &Choices::default(), |c| c.auto_cleanup_stale = false),
            ("Move unused samples out", &Choices::default(), |c| c.take_over_samples = true),
            ("Allow new sample numbers", &Choices::default(), |c| c.allow_schema_growth = false),
        ];
        for (label, before, change) in cases {
            let mut harness = panel(before.clone(), true);
            harness.get_by_role_and_label(Role::CheckBox, label).click();
            harness.run();
            assert_eq!(harness.state().choices, changed(before, change), "{label}");
            assert_eq!(harness.state().flipped, None, "{label}");
        }
    }

    #[test]
    fn every_list_changes_its_own_choice() {
        let muted = changed(&Choices::default(), |c| c.slider_end_mute.enabled = true);
        let cases: [(&str, &str, &Choices, Change); 5] = [
            (TWO_HITS, LATER_WINS, &Choices::default(), |c| c.later_wins = true),
            ("Sound they get", "Soft", &Choices::default(), |c| {
                c.fallback_sound = Some(FallbackSound { set: SampleSet::Soft, sound: Hitsound::Normal, volume: 80 });
            }),
            ("Ends on", "1/4 beats", &muted, |c| c.slider_end_mute.divisors = vec![4]),
            ("File type", "OGG", &Choices::default(), |c| c.mix_format = MixFormat::OggVorbis),
            ("Plays under them", "Skin, soft set", &Choices::default(), |c| c.addition_only_normal = AdditionOnlyNormal::SkinSoft),
        ];
        for (label, item, before, change) in cases {
            let mut harness = panel(before.clone(), false);
            harness.get_by_role_and_label(Role::ComboBox, label).click();
            harness.run();
            harness.get_by_role_and_label(Role::Button, item).click();
            harness.run();
            assert_eq!(harness.state().choices, changed(before, change), "{label}");
        }
    }

    /// It is the switch of the whole app, so the panel only asks for it.
    #[test]
    fn silent_hitnormals_is_asked_for_and_hides_what_plays_instead() {
        let mut harness = panel(Choices::default(), true);
        assert!(harness.query_by_label("Plays under them").is_none());
        harness.get_by_role_and_label(Role::CheckBox, "Silent hitnormals").click();
        harness.run();
        assert_eq!((harness.state().flipped, &harness.state().choices), (Some(false), &Choices::default()));
        assert!(panel(Choices::default(), false).query_by_label("Plays under them").is_some());
    }

    /// The hits of the other drums still have something under them, and the mapper says what.
    #[test]
    fn with_picked_drums_the_panel_still_asks_what_plays_under_the_others() {
        let mut harness = panel(Choices::default(), true);
        harness.state_mut().by_drum = true;
        harness.run();
        assert!(harness.query_by_label("Plays under them").is_some());
    }

    #[test]
    fn the_mute_details_show_only_while_it_is_on() {
        assert!(panel(Choices::default(), true).query_by_label("Shortest slider").is_none());
        let harness = panel(changed(&Choices::default(), |c| c.slider_end_mute.enabled = true), true);
        for text in ["Shortest slider", "3 slider ends without a hit"] {
            assert!(harness.query_by_label(text).is_some(), "{text}");
        }
    }
}
