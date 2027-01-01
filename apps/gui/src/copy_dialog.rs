//! Map › Copy hitsounds…: copy the open difficulty's hitsounds into the mapset's other difficulties.
//! Review output sends `copy_hitsounds`, whose plan the output review (`prompts.rs`) shows before
//! anything is written.

use dawsu_application::{Application, view::SceneSnapshot};
use dawsu_foundation::SampleSet;
use dawsu_hitsounding::copy::{CopyCollisionPolicy, CopyMode, CopyOptions};
use eframe::egui::{self, RichText};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static COPY_DIALOG_SEQ: AtomicU64 = AtomicU64::new(1);

/// The dialog's title when "Import master hitsounds…" opened it.
pub(crate) const IMPORT_TITLE: &str = "Import master hitsounds";
const IMPORT_HELP: &str = "Copies the master's sounds onto matching objects. Nothing is written until you review and apply; a backup is kept.";

const DEFAULT_DIVISORS: &str = "1, 4, 3, 8, 6, 16, 12";
const DEFAULT_MUTED_DIVISORS: &str = "4, 3, 8, 6, 16, 12";
const SETS: [(&str, Option<SampleSet>); 4] =
    [("Keep", None), ("Normal", Some(SampleSet::Normal)), ("Soft", Some(SampleSet::Soft)), ("Drum", Some(SampleSet::Drum))];

pub struct CopyDialog {
    pub open: bool,
    open_id: u64,
    source: PathBuf,
    targets: Vec<(PathBuf, bool)>,
    leniency: f64,
    keep_unmatched: bool,
    later_wins: bool,
    hitsounds: bool,
    bodies: bool,
    sets: bool,
    volumes: bool,
    keep5: bool,
    start_index: u32,
    never_silent: bool,
    storyboard: bool,
    ticks: bool,
    slides: bool,
    satisfied: bool,
    whenever: bool,
    mute: bool,
    divisors: String,
    muted_divisors: String,
    min_length: f64,
    muted_index: String,
    muted_set: usize,
    /// Opened by the Overview's "Import master hitsounds…": its own title and help line,
    /// and the Overview draws it too.
    pub(crate) import_mode: bool,
    fail: String,
}

impl Default for CopyDialog {
    fn default() -> Self {
        CopyDialog {
            open: false,
            open_id: 0,
            source: PathBuf::new(),
            targets: Vec::new(),
            leniency: 5.0,
            keep_unmatched: false,
            later_wins: false,
            hitsounds: true,
            bodies: true,
            sets: true,
            volumes: true,
            keep5: true,
            start_index: 100,
            never_silent: false,
            storyboard: false,
            ticks: false,
            slides: false,
            satisfied: true,
            whenever: false,
            mute: false,
            divisors: DEFAULT_DIVISORS.into(),
            muted_divisors: DEFAULT_MUTED_DIVISORS.into(),
            min_length: 0.5,
            muted_index: String::new(),
            muted_set: 0,
            import_mode: false,
            fail: String::new(),
        }
    }
}

/// Whole non-negative decimal digits only (matches Tauri `/^\d+$/` and `time_sig.rs`).
fn parse_u32_digits(text: &str) -> Option<u32> {
    (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse::<u32>().ok()).flatten()
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(|| dawsu_foundation::display_path(path), |n| n.to_string_lossy().into_owned())
}

fn display_label(path: &std::path::Path, all: &[&std::path::Path]) -> String {
    let short = crate::strip::label(path);
    if all.iter().filter(|p| crate::strip::label(p) == short).count() > 1 { file_name(path) } else { short }
}

/// Tauri `positiveDivisors`: whole numbers from 1, split on commas or spaces; `None` on anything else.
pub(crate) fn divisors(text: &str) -> Option<Vec<u32>> {
    let values: Option<Vec<u32>> =
        text.split(|c: char| c == ',' || c.is_whitespace()).filter(|t| !t.is_empty()).map(|t| parse_u32_digits(t).filter(|&v| v >= 1)).collect();
    values.filter(|v| !v.is_empty())
}

impl CopyDialog {
    /// Opens with the mapset's other difficulties to pick from (Tauri `openCopy`).
    pub fn start(scene: &SceneSnapshot) -> Self {
        let targets = scene.difficulties.iter().filter(|p| **p != scene.path).map(|p| (p.clone(), false)).collect();
        let open_id = COPY_DIALOG_SEQ.fetch_add(1, Ordering::Relaxed);
        CopyDialog { open: true, open_id, source: scene.path.clone(), targets, ..CopyDialog::default() }
    }

    /// Opens for the Overview's "Import master hitsounds…": the open master is the source, the
    /// `ticked` difficulties start ticked, and "Keep unmatched hits" is on, so Review output sends
    /// `integrity::import_options()` (the overview check's options) until the mapper changes one.
    pub fn start_import(scene: &SceneSnapshot, ticked: &[PathBuf]) -> Self {
        Self::import_from(&scene.path, &scene.difficulties, ticked)
    }

    fn import_from(source: &std::path::Path, difficulties: &[PathBuf], ticked: &[PathBuf]) -> Self {
        let targets = difficulties.iter().filter(|p| *p != source).map(|p| (p.clone(), ticked.contains(p))).collect();
        let open_id = COPY_DIALOG_SEQ.fetch_add(1, Ordering::Relaxed);
        CopyDialog { open: true, open_id, source: source.to_path_buf(), targets, keep_unmatched: true, import_mode: true, ..CopyDialog::default() }
    }

    /// The ticked target paths (smoke tests).
    #[cfg(test)]
    pub(crate) fn ticked_targets(&self) -> Vec<PathBuf> {
        self.targets.iter().filter(|t| t.1).map(|t| t.0.clone()).collect()
    }

    /// Slider tick and slide audio only applies while unmatched hits are kept and hitsounds and sample sets are copied.
    fn slider_audio(&self) -> bool {
        self.keep_unmatched && self.hitsounds && self.sets
    }

    /// The targets and options Review output sends, or Tauri's message for a field out of range.
    fn check(&self) -> Result<(Vec<PathBuf>, CopyOptions), &'static str> {
        let targets: Vec<PathBuf> = self.targets.iter().filter(|t| t.1).map(|t| t.0.clone()).collect();
        if targets.is_empty() {
            return Err("Select at least one target difficulty.");
        }
        if !(2..=2_147_483_647).contains(&self.start_index) {
            return Err("The start index must be a whole number from 2 to 2147483647.");
        }
        if !(self.leniency.is_finite() && (0.0..=1000.0).contains(&self.leniency)) {
            return Err("Match hits within goes from 0 to 1000 ms.");
        }
        let (Some(beat_divisors), Some(muted_divisors)) = (
            divisors(if self.mute { &self.divisors } else { DEFAULT_DIVISORS }),
            divisors(if self.mute { &self.muted_divisors } else { DEFAULT_MUTED_DIVISORS }),
        ) else {
            return Err("Use positive whole numbers for beat divisors.");
        };
        let min_length = if self.mute { self.min_length } else { 0.5 };
        if !(min_length.is_finite() && min_length >= 0.0) {
            return Err("Enter a minimum slider length of 0 beats or more.");
        }
        let muted_index = match self.muted_index.trim() {
            "" => None,
            _ if !self.mute => None,
            text => Some(parse_u32_digits(text).ok_or("Enter a valid custom sample index, or leave it blank to keep the existing index.")?),
        };
        let options = CopyOptions {
            mode: if self.keep_unmatched { CopyMode::OverwriteOnlyDefined } else { CopyMode::OverwriteEverything },
            leniency: self.leniency,
            collision_policy: if self.later_wins { CopyCollisionPolicy::LaterWins } else { CopyCollisionPolicy::Merge },
            start_index: self.start_index,
            never_silent_hitnormals: self.never_silent,
            copy_hitsounds: self.hitsounds,
            copy_body_hitsounds: self.bodies,
            copy_sample_sets: self.sets,
            copy_to_slider_ticks: self.slider_audio() && self.ticks,
            copy_to_slider_slides: self.slider_audio() && self.slides,
            copy_volumes: self.volumes,
            always_preserve_5_volume: self.keep5,
            copy_storyboarded_samples: self.storyboard,
            ignore_hitsound_satisfied_samples: self.satisfied,
            ignore_whenever_hitsound: self.whenever,
            mute_slider_ends: self.mute,
            beat_divisors,
            muted_divisors,
            min_length,
            muted_index,
            muted_sample_set: if self.mute { SETS.get(self.muted_set).and_then(|s| s.1) } else { None },
            ..CopyOptions::default()
        };
        Ok((targets, options))
    }

    pub fn show(&mut self, ctx: &egui::Context, app: &mut Application) {
        if !self.open {
            return;
        }
        if app.document().map(|d| d.path.as_path()) != Some(self.source.as_path()) {
            *self = CopyDialog::default();
            return;
        }
        let (_, submit) = self.draw_modal(ctx, app.is_busy(), false);
        if let Some((targets, options)) = submit {
            app.copy_hitsounds(targets, options);
        }
    }

    fn draw_modal(&mut self, ctx: &egui::Context, busy: bool, expand_advanced: bool) -> (egui::Rect, Option<(Vec<PathBuf>, CopyOptions)>) {
        let mut open = true;
        let (mut review, mut cancel) = (false, false);
        let source_name = file_name(&self.source);
        let all_paths: Vec<&std::path::Path> = std::iter::once(self.source.as_path()).chain(self.targets.iter().map(|(p, _)| p.as_path())).collect();
        let source_label = display_label(&self.source, &all_paths);
        let target_labels: Vec<(String, String)> = self.targets.iter().map(|(p, _)| (display_label(p, &all_paths), file_name(p))).collect();
        let empty = self.targets.is_empty();
        let title = if self.import_mode { IMPORT_TITLE } else { "Copy hitsounds" };
        let spec = crate::chrome::ModalSpec::new("copy-hitsounds", title, 480.0);
        let rect = crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                if empty {
                    ui.label("There are no other difficulties in this mapset.");
                    return;
                }
                let scroll_max_h = (ui.available_height() - if self.fail.is_empty() { 0.0 } else { 28.0 } - 28.0).clamp(120.0, 560.0);
                egui::ScrollArea::vertical().id_salt(("copy-body", self.open_id)).max_height(scroll_max_h).auto_shrink([false, true]).show(ui, |ui| {
                    let row = |ui: &mut egui::Ui, label: &str, enabled: bool, add: &mut dyn FnMut(&mut egui::Ui, egui::Id)| {
                        crate::controls::enabled_ui(ui, enabled, |ui| {
                            ui.horizontal(|ui| {
                                let label_id = ui
                                    .allocate_ui_with_layout(egui::vec2(210.0, 18.0), egui::Layout::top_down(egui::Align::LEFT), |ui| ui.label(label).id)
                                    .inner;
                                add(ui, label_id);
                            });
                        });
                    };
                    if self.targets.len() > 1 {
                        let any_on = self.targets.iter().any(|(_, on)| *on);
                        let any_off = self.targets.iter().any(|(_, on)| !*on);
                        ui.horizontal(|ui| {
                            ui.label(format!("Copy from {source_label}")).on_hover_text(&source_name);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if crate::controls::add_enabled(ui, any_on, egui::Button::new("Clear").small()).clicked() {
                                    for (_, on) in &mut self.targets {
                                        *on = false;
                                    }
                                }
                                if crate::controls::add_enabled(ui, any_off, egui::Button::new("Select all").small()).clicked() {
                                    for (_, on) in &mut self.targets {
                                        *on = true;
                                    }
                                }
                            });
                        });
                    } else {
                        ui.label(format!("Copy from {source_label}")).on_hover_text(&source_name);
                    }
                    if self.import_mode {
                        ui.label(RichText::new(IMPORT_HELP).small().weak());
                    }
                    for ((_, on), (label, name)) in self.targets.iter_mut().zip(&target_labels) {
                        crate::chrome::switch_row(ui, on, label, true).on_hover_text(name);
                    }
                    row(ui, crate::hs_labels::MATCH_WITHIN, true, &mut |ui, label_id| {
                        ui.add(egui::DragValue::new(&mut self.leniency).range(0.0..=1000.0).speed(0.5).suffix(" ms")).labelled_by(label_id);
                    });
                    row(ui, "Unmatched target hits", true, &mut |ui, label_id| {
                        crate::controls::combo("copy-mode")
                            .selected_text(if self.keep_unmatched { "Keep unmatched hits" } else { "Overwrite everything" })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.keep_unmatched, false, "Overwrite everything");
                                ui.selectable_value(&mut self.keep_unmatched, true, "Keep unmatched hits");
                            })
                            .response
                            .labelled_by(label_id);
                    });
                    row(ui, crate::hs_labels::TWO_HITS, true, &mut |ui, label_id| {
                        crate::hs_labels::two_hits(ui, "copy-two-hits", &mut self.later_wins).labelled_by(label_id);
                    });
                    crate::chrome::switch_row(ui, &mut self.hitsounds, "Copy hitsounds", true);
                    crate::chrome::switch_row(ui, &mut self.bodies, "Copy slider-body sounds", self.hitsounds);
                    crate::chrome::switch_row(ui, &mut self.sets, "Copy sample sets and indexes", true);
                    crate::chrome::switch_row(ui, &mut self.volumes, crate::hs_labels::COPY_VOLUMES, true);
                    crate::chrome::switch_row(ui, &mut self.keep5, "Keep target hits at 5%", self.volumes);
                    egui::CollapsingHeader::new("Advanced options")
                        .id_salt(("copy-advanced", self.open_id))
                        .icon(crate::controls::fold_arrow)
                        .default_open(expand_advanced)
                        .show(ui, |ui| {
                            row(ui, "Start index", true, &mut |ui, label_id| {
                                ui.add(egui::DragValue::new(&mut self.start_index).range(2..=2_147_483_647)).labelled_by(label_id);
                            });
                            crate::chrome::switch_row(ui, &mut self.never_silent, "Never create silent hitnormals", true);
                            crate::chrome::switch_row(ui, &mut self.storyboard, "Copy storyboard samples", true);
                            let slider_audio = self.slider_audio();
                            crate::chrome::switch_row(ui, &mut self.ticks, crate::hs_labels::COPY_TICK_SAMPLES, slider_audio);
                            crate::chrome::switch_row(ui, &mut self.slides, crate::hs_labels::COPY_SLIDE_SAMPLES, slider_audio);
                            ui.label(
                                RichText::new("Timed storyboard samples play independently of slider tracking and preserve the existing slider sounds.")
                                    .small()
                                    .weak(),
                            );
                            ui.label(
                                RichText::new("Enable Keep unmatched hits, Copy hitsounds, and Copy sample sets and indexes to add timed samples.")
                                    .small()
                                    .weak(),
                            );
                            crate::chrome::switch_row(ui, &mut self.satisfied, "Skip samples a target hit already plays", self.storyboard);
                            crate::chrome::switch_row(ui, &mut self.whenever, "Skip samples at any hit", self.storyboard);
                            crate::chrome::switch_row(ui, &mut self.mute, crate::hs_labels::COPY_MUTE_BY_DIVISOR, true);
                            let mute = self.mute;
                            row(ui, "Beat divisors (highest priority first)", mute, &mut |ui, label_id| {
                                let w = ui.available_width().max(120.0);
                                ui.add(egui::TextEdit::singleline(&mut self.divisors).desired_width(w)).labelled_by(label_id);
                            });
                            row(ui, "Muted beat divisors", mute, &mut |ui, label_id| {
                                let w = ui.available_width().max(120.0);
                                ui.add(egui::TextEdit::singleline(&mut self.muted_divisors).desired_width(w)).labelled_by(label_id);
                            });
                            row(ui, "Minimum slider length (beats)", mute, &mut |ui, label_id| {
                                ui.add(egui::DragValue::new(&mut self.min_length).range(0.0..=f64::MAX).speed(0.05)).labelled_by(label_id);
                            });
                            row(ui, "Muted sample index", mute, &mut |ui, label_id| {
                                ui.add(egui::TextEdit::singleline(&mut self.muted_index).hint_text("Keep").desired_width(80.0)).labelled_by(label_id);
                            });
                            row(ui, "Muted sample set", mute, &mut |ui, label_id| {
                                let selected = SETS.get(self.muted_set).map_or(SETS[0].0, |s| s.0);
                                crate::controls::combo("copy-muted-set")
                                    .selected_text(selected)
                                    .show_ui(ui, |ui| {
                                        for (i, (label, _)) in SETS.iter().enumerate() {
                                            ui.selectable_value(&mut self.muted_set, i, *label);
                                        }
                                    })
                                    .response
                                    .labelled_by(label_id);
                            });
                        });
                });
                if !self.fail.is_empty() {
                    ui.label(RichText::new(&self.fail).color(crate::theme::palette().error));
                }
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if empty {
                        cancel = crate::chrome::secondary_button(ui, "Close", true).clicked();
                    } else {
                        review =
                            crate::chrome::primary_button(ui, "Review output", !busy).on_disabled_hover_text("Wait for the current task to finish").clicked();
                        cancel = crate::chrome::secondary_button(ui, "Cancel", true).clicked();
                    }
                });
            });
        });
        let mut submitted = None;
        if review {
            match self.check() {
                Err(message) => self.fail = message.into(),
                Ok((targets, options)) => {
                    *self = CopyDialog::default();
                    submitted = Some((targets, options));
                }
            }
        } else if cancel || !open {
            *self = CopyDialog::default();
        }
        (rect, submitted)
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/copy_dialog.rs"]
mod tests;
