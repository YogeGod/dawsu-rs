//! The mapset panel: continue its hitsound difficulty, start one, or open any difficulty.

use super::{Start, is_hitsound_version};
use dawsu_application::Application;
use eframe::egui::{self, RichText};
use std::path::PathBuf;

/// Opens or creates what a mapset panel picked.
pub(super) fn open_pick(app: &mut Application, start: &mut Start, pick: Pick) {
    match pick {
        Pick::Open(path) => {
            app.request_open(path);
            start.home = false;
        }
        Pick::Create(reference, starter) => match app.begin_create_hitsound_diff(reference, starter) {
            Ok(()) => (),
            Err(error) => app.set_error(Some(format!("Could not create Hitsound diff: {error}"))),
        },
    }
}

/// What the mapset panel picked.
pub(super) enum Pick {
    Open(PathBuf),
    /// A new [Hitsounds] difficulty timed from this difficulty, with these starter lanes.
    Create(PathBuf, dawsu_application::HsStarterMode),
}

/// The mapset panel (`MapsetIntakeCard`): continue its [Hitsounds] difficulty or start one from a
/// timing reference, or open any osu!standard difficulty.
pub(super) fn mapset_panel(
    ui: &mut egui::Ui,
    set: &dawsu_application::songs_index::SongMapsetEntry,
    reference: &mut Option<String>,
    busy: bool,
) -> Option<Pick> {
    use dawsu_application::HsStarterMode as M;
    let p = &crate::theme::palette();
    let mut pick = None;
    // The difficulties in name order, as the panel lists them.
    let mut diffs: Vec<_> = set.diffs.iter().collect();
    diffs.sort_by(|a, b| a.version.to_lowercase().cmp(&b.version.to_lowercase()).then_with(|| a.path.to_lowercase().cmp(&b.path.to_lowercase())));
    if diffs.is_empty() {
        ui.label(RichText::new("No readable .osu difficulties found in this folder.").color(p.error));
        return None;
    }
    let standard: Vec<_> = diffs.iter().copied().filter(|d| matches!(d.mode, 0 | 2)).collect();
    let standard_plain: Vec<_> = standard.iter().copied().filter(|d| !is_hitsound_version(&d.version)).collect();
    let candidates = if standard_plain.is_empty() { &standard } else { &standard_plain };
    if reference.as_ref().is_none_or(|r| !candidates.iter().any(|d| &d.path == r)) {
        *reference = candidates.first().map(|d| d.path.clone());
    }
    let hs = diffs.iter().find(|d| is_hitsound_version(&d.version));
    let mut create = |ui: &mut egui::Ui, reference: &mut Option<String>| {
        if standard.is_empty() {
            ui.label(RichText::new("No osu!standard or osu!catch difficulty found to copy timing from.").small().color(p.secondary));
            return;
        }
        if standard_plain.len() > 1 {
            ui.horizontal(|ui| {
                ui.label("Timing reference");
                let shown = standard_plain.iter().find(|d| Some(&d.path) == reference.as_ref()).map_or(String::new(), |d| d.version.clone());
                crate::controls::combo(("start-ref", &set.folder)).selected_text(shown).show_ui(ui, |ui| {
                    for d in &standard_plain {
                        if ui.selectable_label(Some(&d.path) == reference.as_ref(), &d.version).clicked() {
                            *reference = Some(d.path.clone());
                        }
                    }
                });
            });
        }
        let enabled = !busy && reference.is_some();
        if crate::controls::add_enabled(
            ui,
            enabled,
            egui::Button::new("Custom samples only\nStarts with 0 lanes. Add your own .wav files or drop them onto the timeline.").wrap(),
        )
        .clicked()
        {
            pick = reference.clone().map(|r| Pick::Create(PathBuf::from(r), M::CustomOnly));
        }
        if crate::controls::add_enabled(
            ui,
            enabled,
            egui::Button::new("12 osu! default lanes\nStarts with osu!'s 12 default skin sounds in Drum Map order.").wrap(),
        )
        .clicked()
        {
            pick = reference.clone().map(|r| Pick::Create(PathBuf::from(r), M::Default12));
        }
        if crate::controls::add_enabled(
            ui,
            enabled,
            egui::Button::new("Drum VST3 kit\nBlank [Hitsounds] diff ready for a drum plugin like GGD P5. Auto-builds the full kit map.").wrap(),
        )
        .clicked()
        {
            pick = reference.clone().map(|r| Pick::Create(PathBuf::from(r), M::Vst3Kit));
        }
    };
    if let Some(hs) = hs {
        let cont = crate::controls::add_enabled(ui, !busy, egui::Button::new(RichText::new(format!("Continue [{}] →", hs.version)).strong())).clicked();
        egui::CollapsingHeader::new("Create another hitsound diff…")
            .id_salt(("start-more", &set.folder))
            .icon(crate::controls::fold_arrow)
            .show(ui, |ui| create(ui, reference));
        if cont {
            pick = Some(Pick::Open(PathBuf::from(&hs.path)));
        }
    } else {
        ui.label(RichText::new("Start a dedicated [Hitsounds] diff").small().strong());
        create(ui, reference);
    }
    ui.label(RichText::new("Or edit a difficulty directly").small().strong());
    ui.horizontal_wrapped(|ui| {
        for d in &diffs {
            let supported = matches!(d.mode, 0 | 2);
            let mut text = d.version.clone();
            if is_hitsound_version(&d.version) {
                text.push_str(" · HS");
            }
            if let Some(mode) = mode_label(d.mode).filter(|_| d.mode != 0) {
                text.push_str(&format!(" · {mode}"));
            }
            let hover = if supported { d.path.clone() } else { format!("{} mode is not supported", mode_label(d.mode).unwrap_or("Unsupported")) };
            if crate::controls::add_enabled(ui, !busy && supported, egui::Button::new(text)).on_hover_text(&hover).on_disabled_hover_text(&hover).clicked() {
                pick = Some(Pick::Open(PathBuf::from(&d.path)));
            }
        }
    });
    ui.label(RichText::new("Auto-backup stays on: your original mapset is snapshotted before any write.").small().color(p.secondary));
    pick
}

fn mode_label(mode: u8) -> Option<&'static str> {
    match mode {
        1 => Some("taiko"),
        2 => Some("catch"),
        3 => Some("mania"),
        _ => None,
    }
}
