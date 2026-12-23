//! The lines Export would change in a difficulty's file.

use dawsu_application::output::{OsuDiffKind, OsuDiffSummary};
use eframe::egui::{self, RichText, Stroke};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The files whose changes are open, with the section each shows (`""` for all).
#[derive(Default)]
pub(super) struct Sections(HashMap<PathBuf, String>);

impl Sections {
    pub(super) fn is_open(&self, path: &Path) -> bool {
        self.0.contains_key(path)
    }

    pub(super) fn toggle(&mut self, path: &Path) {
        if self.0.remove(path).is_none() {
            self.0.insert(path.to_path_buf(), String::new());
        }
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
}

/// The changed lines with a button for each section of the file.
pub(super) fn compare_drawer(ui: &mut egui::Ui, path: &Path, diff: &OsuDiffSummary, sections: &mut Sections) {
    let p = crate::theme::palette();
    let active = sections.0.entry(path.to_path_buf()).or_default();
    if !diff.sections.iter().any(|s| s.section == *active) {
        active.clear();
    }
    if diff.sections.len() > 1 {
        use crate::controls::{Choice, Pick};
        let names: Vec<String> = diff.sections.iter().map(|s| format!("{} +{}/-{}", s.section, s.added, s.removed)).collect();
        let mut choices = vec![Choice::new("", "All", active.is_empty())];
        choices.extend(diff.sections.iter().zip(&names).map(|(s, name)| Choice::new(s.section.as_str(), name, *active == s.section)));
        if let Some(section) = Pick::SMALL.wrapped().show(ui, &choices) {
            *active = section.to_owned();
        }
    }
    egui::Frame::new().fill(p.canvas).stroke(Stroke::new(1.0, p.border)).corner_radius(crate::theme::RADIUS_PANEL).inner_margin(8).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::both().id_salt(("export-diff-scroll", path)).max_height(210.0).show(ui, |ui| {
            let mut last: Option<&str> = None;
            for entry in diff.entries.iter().filter(|e| active.is_empty() || e.section.as_deref().unwrap_or("Header") == active.as_str()) {
                if entry.section.as_deref() != last {
                    last = entry.section.as_deref();
                    if let Some(section) = last {
                        ui.label(RichText::new(section).size(11.0).family(crate::theme::semi_family()).color(p.accent_text_on(p.canvas)));
                    }
                }
                let added = entry.kind == OsuDiffKind::Added;
                let sign_colour = if added { p.play } else { p.error };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(RichText::new(format!("{:>5}", entry.line)).monospace().size(11.0).color(p.disabled));
                    ui.label(RichText::new(if added { "+" } else { "-" }).monospace().size(11.0).color(sign_colour));
                    ui.label(RichText::new(&entry.text).monospace().size(11.0).color(sign_colour));
                });
            }
            let truncated = if active.is_empty() { diff.truncated } else { diff.sections.iter().find(|s| s.section == *active).map_or(0, |s| s.truncated) };
            if truncated > 0 {
                ui.label(
                    RichText::new(format!("… {truncated} more changed {}", if truncated == 1 { "line" } else { "lines" })).size(11.0).italics().color(p.muted),
                );
            }
        });
    });
}
