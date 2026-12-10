//! Map › Copy hitsounds… (Tauri `openCopy` in `editor/dialogs-copy.js`): copy the open difficulty's
//! hitsounds into the mapset's other difficulties. Review output sends `copy_hitsounds`, whose plan
//! the output review (`prompts.rs`) shows before anything is written.

use dawsu_application::{Application, view::SceneSnapshot};
use dawsu_foundation::SampleSet;
use dawsu_hitsounding::copy::{CopyCollisionPolicy, CopyMode, CopyOptions};
use eframe::egui::{self, RichText};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static COPY_DIALOG_SEQ: AtomicU64 = AtomicU64::new(1);

const DEFAULT_DIVISORS: &str = "1, 4, 3, 8, 6, 16, 12";
const DEFAULT_MUTED_DIVISORS: &str = "4, 3, 8, 6, 16, 12";
const SETS: [(&str, Option<SampleSet>); 4] =
    [("Keep", None), ("Normal", Some(SampleSet::Normal)), ("Soft", Some(SampleSet::Soft)), ("Drum", Some(SampleSet::Drum))];

/// The dialog's fields, as Tauri's inputs start them.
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
    import_mode: bool,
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
fn divisors(text: &str) -> Option<Vec<u32>> {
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

    /// Opens for Overview "Import master hitsounds…" (P3-03 S7): pre-ticks `selected_targets` and
    /// sets `keep_unmatched = true` so the submitted options equal `integrity::import_options()`.
    pub fn start_import(scene: &SceneSnapshot, selected_targets: &[PathBuf]) -> Self {
        Self::start_import_paths(&scene.path, &scene.difficulties, selected_targets)
    }

    fn start_import_paths(source: &std::path::Path, difficulties: &[PathBuf], selected_targets: &[PathBuf]) -> Self {
        use dawsu_application::mapset_overview::integrity::same_path;
        let targets = difficulties
            .iter()
            .filter(|p| !same_path(p, source))
            .map(|p| {
                let on = selected_targets.iter().any(|t| same_path(t, p));
                (p.clone(), on)
            })
            .collect();
        let open_id = COPY_DIALOG_SEQ.fetch_add(1, Ordering::Relaxed);
        CopyDialog { open: true, open_id, source: source.to_path_buf(), targets, keep_unmatched: true, import_mode: true, ..CopyDialog::default() }
    }

    /// Slider tick and slide audio only applies while unmatched hits are kept and hitsounds and sample sets are copied.
    fn slider_audio(&self) -> bool {
        self.keep_unmatched && self.hitsounds && self.sets
    }

    /// True when the dialog's current copy options differ from `integrity::import_options()` (m4).
    pub(crate) fn options_differ_from_import_defaults(&self) -> bool {
        let mut probe = CopyDialog {
            targets: vec![(PathBuf::from("probe.osu"), true)],
            ..CopyDialog {
                open: self.open,
                open_id: self.open_id,
                source: self.source.clone(),
                targets: Vec::new(),
                leniency: self.leniency,
                keep_unmatched: self.keep_unmatched,
                later_wins: self.later_wins,
                hitsounds: self.hitsounds,
                bodies: self.bodies,
                sets: self.sets,
                volumes: self.volumes,
                keep5: self.keep5,
                start_index: self.start_index,
                never_silent: self.never_silent,
                storyboard: self.storyboard,
                ticks: self.ticks,
                slides: self.slides,
                satisfied: self.satisfied,
                whenever: self.whenever,
                mute: self.mute,
                divisors: self.divisors.clone(),
                muted_divisors: self.muted_divisors.clone(),
                min_length: self.min_length,
                muted_index: self.muted_index.clone(),
                muted_set: self.muted_set,
                import_mode: self.import_mode,
                fail: String::new(),
            }
        };
        probe.targets = vec![(PathBuf::from("probe.osu"), true)];
        probe.check().map_or(true, |(_, opts)| opts != dawsu_hitsounding::integrity::import_options())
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
            return Err("Enter a Match within value from 0 to 1000 ms.");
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
        let title = if self.import_mode { "Import master hitsounds" } else { "Copy hitsounds" };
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
                        ui.add_enabled_ui(enabled, |ui| {
                            ui.horizontal(|ui| {
                                let label_id = ui
                                    .allocate_ui_with_layout(egui::vec2(210.0, 18.0), egui::Layout::top_down(egui::Align::LEFT), |ui| ui.label(label).id)
                                    .inner;
                                add(ui, label_id);
                            });
                        });
                    };
                    ui.label(format!("Copy from {source_label}")).on_hover_text(&source_name);
                    if self.import_mode {
                        ui.label(
                            RichText::new("Copies the master's sounds onto matching objects. Nothing is written until you review and apply; a backup is kept.")
                                .small()
                                .weak(),
                        );
                        if self.options_differ_from_import_defaults() {
                            ui.label(
                                RichText::new("The overview check uses the Import defaults.")
                                    .small()
                                    .color(crate::theme::palette().warning),
                            );
                        }
                    }
                    for ((_, on), (label, name)) in self.targets.iter_mut().zip(&target_labels) {
                        crate::chrome::switch_row(ui, on, label, true).on_hover_text(name);
                    }
                    row(ui, crate::hs_labels::MATCH_WITHIN, true, &mut |ui, label_id| {
                        ui.add(egui::DragValue::new(&mut self.leniency).range(0.0..=1000.0).speed(0.5)).labelled_by(label_id);
                    });
                    row(ui, "Unmatched target hits", true, &mut |ui, label_id| {
                        egui::ComboBox::from_id_salt("copy-mode")
                            .selected_text(if self.keep_unmatched { "Keep unmatched hits" } else { "Overwrite everything" })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut self.keep_unmatched, false, "Overwrite everything");
                                ui.selectable_value(&mut self.keep_unmatched, true, "Keep unmatched hits");
                            })
                            .response
                            .labelled_by(label_id);
                    });
                    crate::chrome::switch_row(ui, &mut self.later_wins, crate::hs_labels::LATER_WINS, true);
                    crate::chrome::switch_row(ui, &mut self.hitsounds, "Copy hitsounds", true);
                    crate::chrome::switch_row(ui, &mut self.bodies, "Copy slider-body sounds", self.hitsounds);
                    crate::chrome::switch_row(ui, &mut self.sets, "Copy sample sets and indexes", true);
                    crate::chrome::switch_row(ui, &mut self.volumes, crate::hs_labels::COPY_VOLUMES, true);
                    crate::chrome::switch_row(ui, &mut self.keep5, "Keep target hits at 5%", self.volumes);
                    egui::CollapsingHeader::new("Advanced options").id_salt(("copy-advanced", self.open_id)).default_open(expand_advanced).show(ui, |ui| {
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
                            RichText::new("Enable Keep unmatched hits, Copy hitsounds, and Copy sample sets and indexes to add timed samples.").small().weak(),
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
                            egui::ComboBox::from_id_salt("copy-muted-set")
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
                        cancel = crate::chrome::primary_button(ui, "Close", true).clicked();
                    } else {
                        review = crate::chrome::primary_button(ui, "Review output", !busy).clicked();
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
        let d = CopyDialog {
            keep_unmatched: true,
            later_wins: true,
            ticks: true,
            mute: true,
            divisors: "1 2".into(),
            muted_divisors: "2".into(),
            muted_index: "7".into(),
            muted_set: 2,
            ..dialog()
        };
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
        assert_eq!(CopyDialog { leniency: 2000.0, ..dialog() }.check().unwrap_err(), "Enter a Match within value from 0 to 1000 ms.");
        assert_eq!(CopyDialog { mute: true, divisors: "1, 0".into(), ..dialog() }.check().unwrap_err(), "Use positive whole numbers for beat divisors.");
        assert!(CopyDialog { mute: false, divisors: "junk".into(), ..dialog() }.check().is_ok(), "unused while muting is off");
        assert!(CopyDialog { mute: true, muted_index: "x".into(), ..dialog() }.check().is_err());
    }

    #[test]
    fn validation_boundaries_and_toggle_gates_match_tauri() {
        assert_eq!(CopyDialog { start_index: 1, ..dialog() }.check().unwrap_err(), "The start index must be a whole number from 2 to 2147483647.");
        assert!(CopyDialog { start_index: 2, ..dialog() }.check().is_ok());
        assert!(CopyDialog { start_index: 2_147_483_647, ..dialog() }.check().is_ok());
        assert_eq!(CopyDialog { start_index: 2_147_483_648, ..dialog() }.check().unwrap_err(), "The start index must be a whole number from 2 to 2147483647.");

        for bad in [-0.1, 1000.1, f64::NAN, f64::INFINITY] {
            assert_eq!(CopyDialog { leniency: bad, ..dialog() }.check().unwrap_err(), "Enter a Match within value from 0 to 1000 ms.");
        }
        assert!(CopyDialog { leniency: 0.0, ..dialog() }.check().is_ok());
        assert!(CopyDialog { leniency: 1000.0, ..dialog() }.check().is_ok());

        for bad in ["", ", ", "0", "+4", "-1", "4294967296"] {
            assert_eq!(
                CopyDialog { mute: true, divisors: bad.into(), ..dialog() }.check().unwrap_err(),
                "Use positive whole numbers for beat divisors.",
                "divisors={bad:?}"
            );
            assert_eq!(
                CopyDialog { mute: true, muted_divisors: bad.into(), ..dialog() }.check().unwrap_err(),
                "Use positive whole numbers for beat divisors.",
                "muted_divisors={bad:?}"
            );
        }
        let max_div = CopyDialog { mute: true, divisors: "4294967295".into(), muted_divisors: "4, 1, 3".into(), ..dialog() }.check().unwrap().1;
        assert_eq!((max_div.beat_divisors, max_div.muted_divisors), (vec![u32::MAX], vec![4, 1, 3]));
        assert!(CopyDialog { mute: false, divisors: "".into(), muted_divisors: "0".into(), ..dialog() }.check().is_ok());

        for bad in [-0.01, f64::NAN, f64::INFINITY] {
            assert_eq!(CopyDialog { mute: true, min_length: bad, ..dialog() }.check().unwrap_err(), "Enter a minimum slider length of 0 beats or more.");
        }
        assert_eq!(CopyDialog { mute: true, min_length: 0.0, ..dialog() }.check().unwrap().1.min_length, 0.0);
        assert_eq!(CopyDialog { mute: false, min_length: f64::NAN, ..dialog() }.check().unwrap().1.min_length, 0.5);

        assert_eq!(CopyDialog { mute: true, muted_index: "".into(), ..dialog() }.check().unwrap().1.muted_index, None);
        assert_eq!(CopyDialog { mute: true, muted_index: "   ".into(), ..dialog() }.check().unwrap().1.muted_index, None);
        assert_eq!(CopyDialog { mute: true, muted_index: "0".into(), ..dialog() }.check().unwrap().1.muted_index, Some(0));
        assert_eq!(CopyDialog { mute: true, muted_index: "4294967295".into(), ..dialog() }.check().unwrap().1.muted_index, Some(u32::MAX));
        for bad in ["4294967296", "+7", "-1", "1.5"] {
            assert_eq!(
                CopyDialog { mute: true, muted_index: bad.into(), ..dialog() }.check().unwrap_err(),
                "Enter a valid custom sample index, or leave it blank to keep the existing index.",
                "muted_index={bad:?}"
            );
        }
        assert_eq!(CopyDialog { mute: false, muted_index: "+7".into(), ..dialog() }.check().unwrap().1.muted_index, None);

        assert_eq!(CopyDialog { mute: false, muted_set: 3, ..dialog() }.check().unwrap().1.muted_sample_set, None);
        for (idx, want) in [(0, None), (1, Some(SampleSet::Normal)), (2, Some(SampleSet::Soft)), (3, Some(SampleSet::Drum)), (99, None)] {
            assert_eq!(CopyDialog { mute: true, muted_set: idx, ..dialog() }.check().unwrap().1.muted_sample_set, want);
        }

        let enabled = CopyDialog { keep_unmatched: true, hitsounds: true, sets: true, ticks: true, slides: true, ..dialog() }.check().unwrap().1;
        assert!((enabled.copy_to_slider_ticks, enabled.copy_to_slider_slides) == (true, true));
        for disabled in [
            CopyDialog { keep_unmatched: false, hitsounds: true, sets: true, ticks: true, slides: true, ..dialog() },
            CopyDialog { keep_unmatched: true, hitsounds: false, sets: true, ticks: true, slides: true, ..dialog() },
            CopyDialog { keep_unmatched: true, hitsounds: true, sets: false, ticks: true, slides: true, ..dialog() },
        ] {
            let o = disabled.check().unwrap().1;
            assert!(!o.copy_to_slider_ticks && !o.copy_to_slider_slides);
        }
    }

    #[test]
    fn colliding_target_labels_fall_back_to_file_names() {
        let a = PathBuf::from("dir/Song [Easy].osu");
        let b = PathBuf::from("dir/Song [Hard].osu");
        let c = PathBuf::from("dir/Song [Hard] - Copy.osu");
        let unique = [a.as_path(), b.as_path()];
        assert_eq!(display_label(&a, &unique), "Easy");
        assert_eq!(display_label(&b, &unique), "Hard");

        let colliding = [a.as_path(), b.as_path(), c.as_path()];
        assert_eq!(display_label(&a, &colliding), "Easy");
        assert_eq!(display_label(&b, &colliding), "Song [Hard].osu");
        assert_eq!(display_label(&c, &colliding), "Song [Hard] - Copy.osu");
    }

    #[test]
    fn show_closes_when_open_document_changes_or_closes() {
        let scratch = dawsu_test_support::Scratch::new("copy-dialog-stale");
        let mut app = Application::with_data_root(scratch.path("data"));
        let ctx = egui::Context::default();
        let mut d = CopyDialog { source: PathBuf::from("a [Insane].osu"), ..dialog() };
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| d.show(ui.ctx(), &mut app));
        out.textures_delta.clear();
        assert!(!d.open);
    }

    #[test]
    fn modal_stays_within_viewport_when_advanced_and_many_targets_are_open() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let targets = (1..=15).map(|i| (PathBuf::from(format!("Song [Diff {i}].osu")), i == 1)).collect();
        let mut d = CopyDialog {
            open: true,
            source: PathBuf::from("Song [Source].osu"),
            targets,
            mute: true,
            fail: "Select at least one target difficulty.".into(),
            ..CopyDialog::default()
        };
        let raw = |w: f32, h: f32| egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))), ..Default::default() };

        let mut rect_720 = egui::Rect::NOTHING;
        for _ in 0..2 {
            let mut out = ctx.run_ui(raw(1280.0, 720.0), |ui| {
                rect_720 = d.draw_modal(ui.ctx(), false, true).0;
            });
            out.textures_delta.clear();
        }
        assert!(rect_720.width() <= 482.0, "720p width overflow: {:?}", rect_720);
        assert!(rect_720.height() <= 700.0, "720p height overflow: {:?}", rect_720);

        let mut rect_600 = egui::Rect::NOTHING;
        for _ in 0..2 {
            let mut out = ctx.run_ui(raw(800.0, 600.0), |ui| {
                rect_600 = d.draw_modal(ui.ctx(), false, true).0;
            });
            out.textures_delta.clear();
        }
        assert!(rect_600.width() <= 482.0, "600p width overflow: {:?}", rect_600);
        assert!(rect_600.height() <= 580.0, "600p height overflow: {:?}", rect_600);
    }

    #[test]
    fn start_import_ticks_targets_and_submits_integrity_import_options() {
        let source = PathBuf::from("set/Song [Hitsounds].osu");
        let diffs = vec![
            source.clone(),
            PathBuf::from("set/Song [Hard].osu"),
            PathBuf::from("set/Song [Easy].osu"),
        ];
        let d = CopyDialog::start_import_paths(&source, &diffs, &[PathBuf::from("set/Song [Hard].osu")]);
        assert!(d.open && d.import_mode);
        let (targets, opts) = d.check().expect("valid import dialog");
        assert_eq!(targets, vec![PathBuf::from("set/Song [Hard].osu")]);
        assert_eq!(opts, dawsu_hitsounding::integrity::import_options());
        assert!(!d.options_differ_from_import_defaults());
    }

    #[test]
    fn dialog_notes_when_options_differ_from_import_defaults() {
        let source = PathBuf::from("set/Song [Hitsounds].osu");
        let diffs = vec![source.clone(), PathBuf::from("set/Song [Hard].osu")];
        let mut d = CopyDialog::start_import_paths(&source, &diffs, &[PathBuf::from("set/Song [Hard].osu")]);
        assert!(!d.options_differ_from_import_defaults());
        d.keep_unmatched = false;
        assert!(d.options_differ_from_import_defaults());
    }
}
