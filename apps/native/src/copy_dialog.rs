//! Map › Copy hitsounds… (Tauri `openCopy` in `editor/dialogs-copy.js`): copy the open difficulty's
//! hitsounds into the mapset's other difficulties. Review output sends `copy_hitsounds`, whose plan
//! the output review (`prompts.rs`) shows before anything is written.

use dawsu_application::{Application, view::SceneSnapshot};
use dawsu_foundation::SampleSet;
use dawsu_hitsounding::copy::{CopyCollisionPolicy, CopyMode, CopyOptions};
use eframe::egui::{self, RichText};
use std::path::PathBuf;

const DEFAULT_DIVISORS: &str = "1, 4, 3, 8, 6, 16, 12";
const DEFAULT_MUTED_DIVISORS: &str = "4, 3, 8, 6, 16, 12";
const SETS: [(&str, Option<SampleSet>); 4] = [("Keep", None), ("Normal", Some(SampleSet::Normal)), ("Soft", Some(SampleSet::Soft)), ("Drum", Some(SampleSet::Drum))];

/// The dialog's fields, as Tauri's inputs start them.
pub struct CopyDialog {
    pub open: bool,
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
    fail: String,
}

impl Default for CopyDialog {
    fn default() -> Self {
        CopyDialog {
            open: false,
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
            fail: String::new(),
        }
    }
}

/// Tauri `positiveDivisors`: whole numbers from 1, split on commas or spaces; `None` on anything else.
fn divisors(text: &str) -> Option<Vec<u32>> {
    let values: Option<Vec<u32>> = text.split(|c: char| c == ',' || c.is_whitespace()).filter(|t| !t.is_empty()).map(|t| t.parse::<u32>().ok().filter(|&v| v >= 1)).collect();
    values.filter(|v| !v.is_empty())
}

impl CopyDialog {
    /// Opens with the mapset's other difficulties to pick from (Tauri `openCopy`).
    pub fn start(scene: &SceneSnapshot) -> Self {
        let targets = scene.difficulties.iter().filter(|p| **p != scene.path).map(|p| (p.clone(), false)).collect();
        CopyDialog { open: true, source: scene.path.clone(), targets, ..CopyDialog::default() }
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
            return Err("Enter a timing tolerance from 0 to 1000 ms.");
        }
        let (Some(beat_divisors), Some(muted_divisors)) = (divisors(if self.mute { &self.divisors } else { DEFAULT_DIVISORS }), divisors(if self.mute { &self.muted_divisors } else { DEFAULT_MUTED_DIVISORS })) else {
            return Err("Use positive whole numbers for beat divisors.");
        };
        let min_length = if self.mute { self.min_length } else { 0.5 };
        if !(min_length.is_finite() && min_length >= 0.0) {
            return Err("Enter a minimum slider length of 0 beats or more.");
        }
        let muted_index = match self.muted_index.trim() {
            "" => None,
            _ if !self.mute => None,
            text => Some(text.parse::<u32>().map_err(|_| "Enter a valid custom sample index, or leave it blank to keep the existing index.")?),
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
            muted_sample_set: if self.mute { SETS[self.muted_set].1 } else { None },
            ..CopyOptions::default()
        };
        Ok((targets, options))
    }

    pub fn show(&mut self, ctx: &egui::Context, app: &mut Application) {
        if !self.open {
            return;
        }
        let mut open = true;
        let (mut review, mut cancel) = (false, false);
        let spec = crate::chrome::ModalSpec::new("copy-hitsounds", "Copy hitsounds", 480.0);
        crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
            m.body(|ui| {
                if self.targets.is_empty() {
                    ui.label("There are no other difficulties in this mapset.");
                    return;
                }
                let row = |ui: &mut egui::Ui, label: &str, enabled: bool, add: &mut dyn FnMut(&mut egui::Ui)| {
                    ui.add_enabled_ui(enabled, |ui| {
                        ui.horizontal(|ui| {
                            ui.add_sized([210.0, 18.0], egui::Label::new(label));
                            add(ui);
                        });
                    });
                };
                ui.label(format!("Copy from {}", crate::strip::label(&self.source)));
                for (path, on) in &mut self.targets {
                    crate::chrome::switch_row(ui, on, &crate::strip::label(path), true);
                }
                row(ui, "Timing tolerance (ms)", true, &mut |ui| {
                    ui.add(egui::DragValue::new(&mut self.leniency).range(0.0..=1000.0).speed(0.5));
                });
                row(ui, "Unmatched target hits", true, &mut |ui| {
                    egui::ComboBox::from_id_salt("copy-mode").selected_text(if self.keep_unmatched { "Keep unmatched hits" } else { "Overwrite everything" }).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.keep_unmatched, false, "Overwrite everything");
                        ui.selectable_value(&mut self.keep_unmatched, true, "Keep unmatched hits");
                    });
                });
                crate::chrome::switch_row(ui, &mut self.later_wins, "Later moment wins on nearby hits", true);
                crate::chrome::switch_row(ui, &mut self.hitsounds, "Copy hitsounds", true);
                crate::chrome::switch_row(ui, &mut self.bodies, "Copy slider-body sounds", self.hitsounds);
                crate::chrome::switch_row(ui, &mut self.sets, "Copy sample sets and indexes", true);
                crate::chrome::switch_row(ui, &mut self.volumes, "Copy volumes", true);
                crate::chrome::switch_row(ui, &mut self.keep5, "Keep target hits at 5%", self.volumes);
                egui::CollapsingHeader::new("Advanced options").id_salt("copy-advanced").show(ui, |ui| {
                    row(ui, "Start index", true, &mut |ui| {
                        ui.add(egui::DragValue::new(&mut self.start_index).range(2..=2_147_483_647));
                    });
                    crate::chrome::switch_row(ui, &mut self.never_silent, "Never create silent hitnormals", true);
                    crate::chrome::switch_row(ui, &mut self.storyboard, "Copy storyboard samples", true);
                    let slider_audio = self.slider_audio();
                    crate::chrome::switch_row(ui, &mut self.ticks, "Add timed samples at slider ticks", slider_audio);
                    crate::chrome::switch_row(ui, &mut self.slides, "Add timed samples during slides", slider_audio);
                    ui.label(RichText::new("Timed storyboard samples play independently of slider tracking and preserve the existing slider sounds.").small().weak());
                    ui.label(RichText::new("Enable Keep unmatched hits, Copy hitsounds, and Copy sample sets and indexes to add timed samples.").small().weak());
                    crate::chrome::switch_row(ui, &mut self.satisfied, "Skip samples a target hit already plays", self.storyboard);
                    crate::chrome::switch_row(ui, &mut self.whenever, "Skip samples at any hit", self.storyboard);
                    crate::chrome::switch_row(ui, &mut self.mute, "Mute unmatched slider and spinner ends", true);
                    let mute = self.mute;
                    row(ui, "Beat divisors (highest priority first)", mute, &mut |ui| {
                        ui.text_edit_singleline(&mut self.divisors);
                    });
                    row(ui, "Muted beat divisors", mute, &mut |ui| {
                        ui.text_edit_singleline(&mut self.muted_divisors);
                    });
                    row(ui, "Minimum slider length (beats)", mute, &mut |ui| {
                        ui.add(egui::DragValue::new(&mut self.min_length).range(0.0..=f64::MAX).speed(0.05));
                    });
                    row(ui, "Muted sample index", mute, &mut |ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.muted_index).hint_text("Keep").desired_width(80.0));
                    });
                    row(ui, "Muted sample set", mute, &mut |ui| {
                        egui::ComboBox::from_id_salt("copy-muted-set").selected_text(SETS[self.muted_set].0).show_ui(ui, |ui| {
                            for (i, (label, _)) in SETS.iter().enumerate() {
                                ui.selectable_value(&mut self.muted_set, i, *label);
                            }
                        });
                    });
                });
                if !self.fail.is_empty() {
                    ui.label(RichText::new(&self.fail).color(crate::theme::palette().error));
                }
            });
            m.footer(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    review = crate::chrome::primary_button(ui, "Review output", !app.is_busy() && !self.targets.is_empty()).clicked();
                    cancel = crate::chrome::secondary_button(ui, if self.targets.is_empty() { "Close" } else { "Cancel" }, true).clicked();
                });
            });
        });
        if review {
            match self.check() {
                Err(message) => self.fail = message.into(),
                Ok((targets, options)) => {
                    *self = CopyDialog::default();
                    app.copy_hitsounds(targets, options);
                }
            }
        } else if cancel || !open {
            *self = CopyDialog::default();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog() -> CopyDialog {
        CopyDialog { open: true, targets: vec![(PathBuf::from("a [Hard].osu"), true), (PathBuf::from("a [Easy].osu"), false)], ..CopyDialog::default() }
    }

    #[test]
    fn review_sends_the_picked_targets_and_tauri_s_defaults() {
        let (targets, options) = dialog().check().unwrap();
        assert_eq!(targets, [PathBuf::from("a [Hard].osu")]);
        assert_eq!(options, CopyOptions::default(), "Tauri's dialog defaults are CopyOptions' defaults");
    }

    #[test]
    fn the_fields_map_onto_copy_options() {
        let d = CopyDialog { keep_unmatched: true, later_wins: true, ticks: true, mute: true, divisors: "1 2".into(), muted_divisors: "2".into(), muted_index: "7".into(), muted_set: 2, ..dialog() };
        let (_, o) = d.check().unwrap();
        assert_eq!(o.mode, CopyMode::OverwriteOnlyDefined);
        assert_eq!(o.collision_policy, CopyCollisionPolicy::LaterWins);
        assert!(o.copy_to_slider_ticks, "kept hits, hitsounds and sets copied");
        assert!(!CopyDialog { keep_unmatched: false, ticks: true, ..dialog() }.check().unwrap().1.copy_to_slider_ticks, "not when overwriting everything");
        assert_eq!((o.beat_divisors, o.muted_divisors, o.muted_index, o.muted_sample_set), (vec![1, 2], vec![2], Some(7), Some(SampleSet::Soft)));
    }

    #[test]
    fn out_of_range_fields_give_tauri_s_messages() {
        assert_eq!(CopyDialog { targets: vec![(PathBuf::from("x"), false)], ..dialog() }.check().unwrap_err(), "Select at least one target difficulty.");
        assert_eq!(CopyDialog { leniency: 2000.0, ..dialog() }.check().unwrap_err(), "Enter a timing tolerance from 0 to 1000 ms.");
        assert_eq!(CopyDialog { mute: true, divisors: "1, 0".into(), ..dialog() }.check().unwrap_err(), "Use positive whole numbers for beat divisors.");
        assert!(CopyDialog { mute: false, divisors: "junk".into(), ..dialog() }.check().is_ok(), "unused while muting is off");
        assert!(CopyDialog { mute: true, muted_index: "x".into(), ..dialog() }.check().is_err());
    }
}
