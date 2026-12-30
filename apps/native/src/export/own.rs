//! The mapper's own hitsounds in a difficulty (owner, 2026-12-23). Export keeps what the mapper changed
//! there since the last one. An open row lists it and can let the export have it, for this Export.

use super::hit_timeline::Sounds;
use super::words::Tone;
use super::{rows, words};
use dawsu_application::OwnChoices;
use dawsu_application::output::OwnHits;
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};
use dawsu_hitsounding::copy::own_changes::{KeptChange, Key};
use eframe::egui::{self, RichText, vec2};
use std::path::Path;

/// How many changes show at first, and how many more each click on "and 9 more" shows.
const FIRST: usize = 4;
const MORE: usize = 40;
const USE_EXPORT: &str = "Use the export instead";
const KEEP_MINE: &str = "Keep mine";

/// What the check found.
#[derive(Default)]
pub(super) struct Own {
    /// Objects with hitsounds of their own, when dawsu! knows no Export into this difficulty.
    pub(super) unknown: usize,
    kept: Vec<Change>,
}

struct Change {
    key: Key,
    ms: f64,
    /// What the object plays, in the names of the main timeline.
    sounds: String,
    whole: bool,
}

/// What the mapper chose for one difficulty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Chosen {
    keep_all: bool,
    drop_all: bool,
    dropped: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Ask {
    Show(f64),
    /// The first Export keeps all hitsounds, or replaces them.
    KeepAll(bool),
    /// The export has all changes, or none.
    DropAll(bool),
    /// The export has this change.
    Drop(Key),
    /// The mapper keeps the single changes again.
    KeepDropped,
}

/// The sounds to show for a hit: without the hitnormal, unless there is nothing else.
pub(super) fn shown_lanes(change: &KeptChange) -> impl Iterator<Item = &SampleIdentity> {
    let normal = |lane: &SampleIdentity| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Normal), .. });
    let alone = change.lanes.iter().all(normal);
    change.lanes.iter().filter(move |lane| alone || !normal(lane))
}

impl Own {
    pub(super) fn of(own: &OwnHits, sounds: &Sounds) -> Self {
        let kept = own.kept.iter().map(|change| Change {
            key: change.key,
            ms: change.time.ms(),
            sounds: shown_lanes(change).map(|lane| sounds.line_of(lane).1).collect::<Vec<_>>().join(" + "),
            whole: change.whole,
        });
        Self { unknown: own.unknown, kept: kept.collect() }
    }

    pub(super) fn count(&self) -> usize {
        self.kept.len()
    }
}

impl Chosen {
    pub(super) fn of(choices: &OwnChoices, path: &Path) -> Self {
        Self {
            keep_all: choices.keep_all.contains(path),
            drop_all: choices.drop_all.contains(path),
            dropped: choices.drop.get(path).map_or(0, |keys| keys.len()),
        }
    }
}

/// Takes over what the mapper asked for the difficulty `path`.
pub(super) fn choose(choices: &mut OwnChoices, path: &Path, ask: Ask) {
    let path = path.to_path_buf();
    match ask {
        Ask::Show(_) => {}
        Ask::KeepAll(true) => drop(choices.keep_all.insert(path)),
        Ask::KeepAll(false) => {
            choices.keep_all.remove(&path);
            choices.drop.remove(&path);
        }
        Ask::DropAll(true) => drop(choices.drop_all.insert(path)),
        Ask::DropAll(false) => drop(choices.drop_all.remove(&path)),
        Ask::Drop(key) => drop(choices.drop.entry(path).or_default().insert(key)),
        Ask::KeepDropped => drop(choices.drop.remove(&path)),
    }
}

/// What the closed row says about it. `writes`: Export changes the file in the mapset.
pub(super) fn status(own: &Own, chosen: Chosen, writes: bool) -> Option<(Tone, String)> {
    if chosen.drop_all || chosen.dropped > 0 && own.count() == 0 {
        return Some((Tone::Warning, "your changes give way".into()));
    }
    if own.count() > 0 {
        return Some((Tone::Good, words::own_kept(own.count())));
    }
    (own.unknown > 0 && !chosen.keep_all && writes).then(|| (Tone::Warning, "replaces the hitsounds it has".into()))
}

/// `changes`: the file would change. `into_mapset`: as for the row.
pub(super) fn draw(ui: &mut egui::Ui, own: &Own, chosen: Chosen, changes: bool, into_mapset: bool) -> Option<Ask> {
    if chosen.drop_all {
        return line(ui, "The export replaces your changes here.", KEEP_MINE).then_some(Ask::DropAll(false));
    }
    if own.unknown > 0 && !chosen.keep_all {
        if !changes {
            return None;
        }
        return line(ui, &words::unknown(own.unknown, into_mapset), KEEP_MINE).then_some(Ask::KeepAll(true));
    }
    let mut asked = None;
    if own.count() > 0 || chosen.keep_all {
        let text = if own.count() == 0 { "Your hitsounds here stay.".into() } else { format!("{}.", words::own_stay(own.count())) };
        if line(ui, &text, USE_EXPORT) {
            asked = Some(if chosen.keep_all { Ask::KeepAll(false) } else { Ask::DropAll(true) });
        }
        asked = list(ui, own).or(asked);
    }
    if chosen.dropped > 0 && line(ui, &words::own_dropped(chosen.dropped), KEEP_MINE) {
        asked = Some(Ask::KeepDropped);
    }
    asked
}

/// One sentence with a button at its right.
fn line(ui: &mut egui::Ui, text: &str, button: &str) -> bool {
    let p = crate::theme::palette();
    let mut clicked = false;
    rows::bar(ui, p.focus, |ui| {
        // The row is as tall as the button, where a layout alone takes all the height there is.
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                clicked = rows::small_button(ui, button, false, 0.0).clicked();
                ui.add_space(8.0);
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(text).size(12.5).color(p.text)).truncate());
                });
            });
        });
    });
    clicked
}

fn list(ui: &mut egui::Ui, own: &Own) -> Option<Ask> {
    let p = crate::theme::palette();
    let mut asked = None;
    let id = ui.scope_id().with("own changes");
    let most = ui.data(|data| data.get_temp(id)).unwrap_or(FIRST);
    ui.spacing_mut().item_spacing.y = 4.0;
    for change in own.kept.iter().take(most) {
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            if rows::time_button(ui, change.ms) {
                asked = Some(Ask::Show(change.ms));
            }
            let at = words::time(change.ms);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(8.0);
                let button = ui.add(egui::Button::new(RichText::new("Use the export").size(11.5)).min_size(vec2(0.0, 26.0)));
                button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), format!("Use the export at {at}")));
                if button.on_hover_text("This hit gets the sound of the open difficulty").clicked() {
                    asked = Some(Ask::Drop(change.key));
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let label = ui.add(egui::Label::new(RichText::new(&change.sounds).size(12.5).color(p.secondary)).truncate());
                    if change.whole {
                        label.on_hover_text(words::OWN_WHOLE);
                    }
                });
            });
        });
    }
    let more = own.count().saturating_sub(most);
    if more > 0 && ui.link(RichText::new(format!("and {more} more")).size(12.0).color(p.secondary)).clicked() {
        ui.data_mut(|data| data.insert_temp(id, most + MORE));
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_belongs_to_one_difficulty_and_can_be_taken_back() {
        let (easy, hard) = (Path::new("easy.osu"), Path::new("hard.osu"));
        let mut choices = OwnChoices::default();
        choose(&mut choices, easy, Ask::Drop((1000, 0, 0)));
        choose(&mut choices, easy, Ask::Drop((2000, 0, 1)));
        choose(&mut choices, hard, Ask::DropAll(true));
        assert_eq!(Chosen::of(&choices, easy), Chosen { dropped: 2, ..Chosen::default() });
        assert_eq!(Chosen::of(&choices, hard), Chosen { drop_all: true, ..Chosen::default() });
        choose(&mut choices, easy, Ask::KeepDropped);
        choose(&mut choices, hard, Ask::DropAll(false));
        assert_eq!(choices, OwnChoices::default());
        choose(&mut choices, easy, Ask::KeepAll(true));
        choose(&mut choices, easy, Ask::Drop((1000, 0, 0)));
        choose(&mut choices, easy, Ask::KeepAll(false));
        assert_eq!(choices, OwnChoices::default(), "all of it follows the export");
    }
}
