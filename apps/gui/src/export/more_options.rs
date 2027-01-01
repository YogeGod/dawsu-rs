//! The closed fold at the end of Export's settings, with the switches that came from Copy.

use super::settings_panel::{choice, number, row, switch};
use crate::copy_dialog::divisors;
use crate::hs_labels::{COPY_MUTE_BY_DIVISOR, COPY_SLIDE_SAMPLES, COPY_TICK_SAMPLES};
use dawsu_application::CopySwitches;
use dawsu_foundation::SampleSet;
use eframe::egui::{self, RichText};

pub(super) const TITLE: &str = "More options";
const SETS: [(Option<SampleSet>, &str); 4] =
    [(None, "Keep"), (Some(SampleSet::Normal), "Normal"), (Some(SampleSet::Soft), "Soft"), (Some(SampleSet::Drum), "Drum")];

fn number_valid(number: u32) -> bool {
    (2..=i32::MAX as u32).contains(&number)
}

fn length_valid(beats: f64) -> bool {
    beats.is_finite() && beats >= 0.0
}

/// A list that is empty holds a text that is no list of beats.
pub(super) fn valid(s: &CopySwitches) -> bool {
    let beats = |list: &[u32]| !list.is_empty() && !list.contains(&0);
    number_valid(s.first_number) && (!s.mute_by_beat || beats(&s.beats) && beats(&s.muted_beats) && length_valid(s.muted_min_beats))
}

/// `volumes`: whether Copy volumes is on.
pub(super) fn draw(ui: &mut egui::Ui, s: &mut CopySwitches, volumes: bool) {
    let title = RichText::new(TITLE).size(12.5).color(crate::theme::palette().secondary);
    egui::CollapsingHeader::new(title).id_salt("export-more-options").icon(crate::controls::fold_arrow).show_unindented(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        switch(
            ui,
            "Keep hits without a match",
            "Objects without a hit keep the sounds they have. A hit you took away since the last Export stays in them too.",
            &mut s.keep_unmatched,
        );
        switch(ui, "Copy hitsounds", "Off: only volumes, sample sets and numbers change.", &mut s.hitsounds);
        only_if(ui, s.hitsounds, |ui| switch(ui, "Copy slider body sounds", "", &mut s.slider_bodies));
        switch(ui, "Copy sample sets and numbers", "", &mut s.sample_sets);
        only_if(ui, volumes, |ui| switch(ui, "Keep hits at 5%", "Objects at 5% volume stay at 5%.", &mut s.keep_five));
        row(ui, "First sample number", "New mixed sounds get numbers from here on.", |ui, id| {
            let valid = number_valid(s.first_number);
            number(ui, id, valid, egui::DragValue::new(&mut s.first_number).range(2..=i32::MAX as u32));
        });
        switch(ui, "Never create silent hitnormals", "An object that would get one keeps its own sound.", &mut s.never_silent);

        let tip = "With Keep hits without a match on, timed samples that are already there stay as they are, also their volume. Without it, Export replaces them all.";
        switch(ui, "Copy storyboard samples", tip, &mut s.storyboard);
        only_if(ui, s.storyboard, |ui| switch(ui, "Skip samples a hit already plays", "", &mut s.skip_played));
        only_if(ui, s.storyboard, |ui| switch(ui, "Skip samples at any hit", "", &mut s.skip_at_hits));
        let timed = s.timed_allowed();
        let tip = "For hits without an object. Needs Keep hits without a match, Copy hitsounds and Copy sample sets and numbers.";
        only_if(ui, timed, |ui| switch(ui, COPY_TICK_SAMPLES, tip, &mut s.on_ticks));
        only_if(ui, timed, |ui| switch(ui, COPY_SLIDE_SAMPLES, tip, &mut s.on_slides));

        switch(ui, COPY_MUTE_BY_DIVISOR, "Used instead of Mute slider ends (5%).", &mut s.mute_by_beat);
        if s.mute_by_beat {
            mute(ui, s);
        }
    });
}

fn only_if<R>(ui: &mut egui::Ui, on: bool, add: impl FnOnce(&mut egui::Ui) -> R) {
    crate::controls::enabled_ui(ui, on, add);
}

fn mute(ui: &mut egui::Ui, s: &mut CopySwitches) {
    ui.indent("export-mute-by-beat", |ui| {
        beats(ui, "Beat divisors", "The first one that an end falls on decides.", &mut s.beats);
        beats(ui, "Muted beat divisors", "An end on one of these is muted.", &mut s.muted_beats);
        row(ui, "Shortest slider to mute", "", |ui, id| {
            let valid = length_valid(s.muted_min_beats);
            number(ui, id, valid, egui::DragValue::new(&mut s.muted_min_beats).range(0.0..=f64::MAX).speed(0.05).suffix(" beats"));
        });
        row(ui, "Muted sample number", "Keep: the number the end has.", |ui, id| {
            // Below 0 stands for Keep.
            let mut now = s.muted_number.map_or(-1, i64::from);
            let value = egui::DragValue::new(&mut now)
                .range(-1..=i64::from(i32::MAX))
                .custom_formatter(|number, _| if number < 0.0 { "Keep".into() } else { format!("{number:.0}") })
                .custom_parser(|text| text.trim().parse::<u32>().map(f64::from).ok().or_else(|| text.trim().eq_ignore_ascii_case("keep").then_some(-1.0)));
            ui.add(value).labelled_by(id);
            s.muted_number = u32::try_from(now).ok();
        });
        choice(ui, "export-muted-set", "Muted sample set", "", &mut s.muted_set, &SETS);
    });
}

/// A list such as "1, 4, 3". What is typed stays on screen while it is no list, and the list is empty.
fn beats(ui: &mut egui::Ui, label: &str, tip: &str, list: &mut Vec<u32>) {
    row(ui, label, tip, |ui, id| {
        let kept = egui::Id::unique(("export-beats", label));
        let typed = ui.data(|data| data.get_temp::<String>(kept)).filter(|text| divisors(text).unwrap_or_default() == *list);
        let mut text = typed.unwrap_or_else(|| list.iter().map(u32::to_string).collect::<Vec<_>>().join(", "));
        if list.is_empty() {
            ui.visuals_mut().override_text_color = Some(crate::theme::palette().error);
        }
        if ui.add(egui::TextEdit::singleline(&mut text).desired_width(130.0)).labelled_by(id).changed() {
            *list = divisors(&text).unwrap_or_default();
        }
        ui.data_mut(|data| data.insert_temp(kept, text));
    });
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/export/more_options.rs"]
mod tests;
