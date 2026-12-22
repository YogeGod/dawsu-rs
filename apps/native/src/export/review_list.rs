//! Export's per-moment review list (P3-01 S3): for each included target, the source moments
//! grouped as Doesn't fit, Unmatched, Overridden, On slider body and Matched. A click (or Enter / Space on a
//! focused row) moves the playhead to the moment's source time; Export stays open.
//!
//! The rows are built once per preview (`ReviewList::refresh`, keyed by preview id), never per frame.

use dawsu_application::{ExportPreview, verdict::MomentGroups};
use dawsu_hitsounding::copy::{MomentOutcome, MomentReport};
use eframe::egui::{self, RichText};
use std::path::{Path, PathBuf};

/// At most this many rows are kept per group; the title still shows the full count.
const MAX_ROWS: usize = 2_000;
/// Visible height of one group's rows before they scroll.
const GROUP_HEIGHT: f32 = 200.0;

/// The plain reason a row shows, with its distance in ms where there is one.
pub(super) fn reason(outcome: &MomentOutcome) -> String {
    match outcome {
        MomentOutcome::OutsideTolerance { distance_ms, .. } => format!("Nearest object is {distance_ms:.0} ms away"),
        MomentOutcome::NoTarget => "No hit objects in this difficulty".into(),
        MomentOutcome::DisplacedByLaterMoment { .. } => "Overridden by a later moment".into(),
        MomentOutcome::OnSliderBody { .. } => "On slider body".into(),
        MomentOutcome::Matched { distance_ms, .. } => format!("Matched · {distance_ms:.0} ms"),
        MomentOutcome::DoesNotFit { target_time, reason, .. } => dawsu_application::problem_description(reason, target_time.ms()),
    }
}

struct Row {
    time_ms: f64,
    time: String,
    reason: String,
}

struct Group {
    title: &'static str,
    total: usize,
    open: bool,
    rows: Vec<Row>,
}

struct TargetReview {
    path: PathBuf,
    name: String,
    groups: [Group; 5],
}

fn group(title: &'static str, open: bool, moments: &[MomentReport]) -> Group {
    let rows = moments
        .iter()
        .take(MAX_ROWS)
        .map(|m| {
            let time_ms = m.source_time.ms();
            // `clock` clamps to 0; a lead-in moment keeps its minus sign here.
            let time = if time_ms < 0.0 { format!("-{}", crate::transport::clock(-time_ms)) } else { crate::transport::clock(time_ms) };
            Row { time_ms, time, reason: reason(&m.outcome) }
        })
        .collect();
    Group { title, total: moments.len(), open, rows }
}

fn target_review(path: PathBuf, groups: &MomentGroups) -> TargetReview {
    let name = super::difficulty_name(&path);
    TargetReview {
        path,
        name,
        groups: [
            group("Doesn't fit", true, &groups.does_not_fit),
            group("Unmatched", true, &groups.unmatched),
            group("Overridden", false, &groups.overridden),
            group("On slider body", false, &groups.on_slider_body),
            group("Matched", false, &groups.matched),
        ],
    }
}

/// The review rows of the preview they were built for.
#[derive(Default)]
pub(super) struct ReviewList {
    preview: Option<u64>,
    targets: Vec<TargetReview>,
    /// The hits of each difficulty.
    pub(super) hits: super::left_out::Hits,
}

impl ReviewList {
    /// Rebuilds the rows only when a different preview (or none) is shown.
    pub(super) fn refresh(&mut self, preview: Option<&ExportPreview>) {
        if self.preview != preview.map(|p| p.id) {
            self.hits = preview.map(|p| p.plan.hit_counts()).unwrap_or_default();
        }
        self.rebuild_for(preview.map(|p| p.id), || {
            let p = preview.expect("an id comes only from a preview");
            p.plan.moment_groups().into_iter().map(|(path, groups)| target_review(path, &groups)).collect()
        });
    }

    /// Runs `build` only when `id` differs from the last one; no preview clears the rows.
    fn rebuild_for(&mut self, id: Option<u64>, build: impl FnOnce() -> Vec<TargetReview>) {
        if self.preview == id {
            return;
        }
        self.preview = id;
        self.targets = if id.is_some() { build() } else { Vec::new() };
    }

    /// Draws every target's groups; returns the source time of a row the user picked.
    pub(super) fn draw(&self, ui: &mut egui::Ui) -> Option<f64> {
        let p = crate::theme::palette();
        let mut jump = None;
        let targets: Vec<&TargetReview> = self.targets.iter().filter(|t| t.groups.iter().any(|g| g.total > 0)).collect();
        if targets.is_empty() {
            return None;
        }
        ui.label(RichText::new("Moments").size(12.5).family(crate::theme::semi_family()).color(p.secondary));
        for target in targets {
            ui.push_id(&target.path, |ui| {
                ui.label(RichText::new(format!("In {}", target.name)).size(12.0).color(p.muted));
                for g in target.groups.iter().filter(|g| g.total > 0) {
                    draw_group(ui, &target.path, g, &mut jump);
                }
            });
        }
        jump
    }
}

fn draw_group(ui: &mut egui::Ui, path: &Path, g: &Group, jump: &mut Option<f64>) {
    let p = crate::theme::palette();
    egui::CollapsingHeader::new(format!("{} ({})", g.title, g.total)).id_salt(("export-review-group", path, g.title)).default_open(g.open).show(ui, |ui| {
        let mut draw_row = |ui: &mut egui::Ui, i: usize| {
            let row = &g.rows[i];
            ui.push_id(i, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&row.time).monospace().size(11.0).color(p.muted));
                    let go = ui.button(RichText::new(&row.reason).size(11.5)).on_hover_text(format!("Go to {}", row.time));
                    if go.clicked() {
                        *jump = Some(row.time_ms);
                    }
                });
            });
        };
        if g.rows.len() <= 8 {
            for i in 0..g.rows.len() {
                draw_row(ui, i);
            }
        } else {
            let row_h = ui.spacing().interact_size.y;
            egui::ScrollArea::vertical().id_salt(("export-review-rows", path, g.title)).max_height(GROUP_HEIGHT).auto_shrink([false, true]).show_rows(
                ui,
                row_h,
                g.rows.len(),
                |ui, range| {
                    for i in range {
                        draw_row(ui, i);
                    }
                },
            );
        }
        if g.total > g.rows.len() {
            ui.label(RichText::new(format!("Showing the first {} of {}", g.rows.len(), g.total)).size(11.0).color(p.muted));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::verdict::group_moments;
    use dawsu_foundation::SongTime;
    use dawsu_hitsounding::{Place, ProblemKind};

    fn at(ms: f64, outcome: MomentOutcome) -> MomentReport {
        MomentReport { source_time: SongTime::from_ms(ms), lanes: Vec::new(), outcome }
    }

    #[test]
    fn reasons_use_plain_mapper_words_with_the_distance() {
        let t = SongTime::from_ms(0.0);
        assert_eq!(reason(&MomentOutcome::OutsideTolerance { nearest_target: t, distance_ms: 6.0 }), "Nearest object is 6 ms away");
        assert_eq!(reason(&MomentOutcome::NoTarget), "No hit objects in this difficulty");
        assert_eq!(reason(&MomentOutcome::DisplacedByLaterMoment { target_time: t, target_place: Place::NoObject }), "Overridden by a later moment");
        assert_eq!(reason(&MomentOutcome::OnSliderBody { target_time: t }), "On slider body");
        assert_eq!(reason(&MomentOutcome::Matched { target_time: t, target_place: Place::NoObject, distance_ms: 2.0 }), "Matched · 2 ms");
        let no_room = MomentOutcome::DoesNotFit { target_time: t, target_place: Place::NoObject, reason: ProblemKind::LookupWindowTaken };
        assert_eq!(reason(&no_room), "Another timing line or hit is too close to place the green line needed by this hit.");
    }

    #[test]
    fn rows_keep_group_order_time_text_and_the_full_count() {
        let moments = [
            at(1500.0, MomentOutcome::OutsideTolerance { nearest_target: SongTime::from_ms(1506.0), distance_ms: 6.0 }),
            at(1000.0, MomentOutcome::Matched { target_time: SongTime::from_ms(1000.0), target_place: Place::NoObject, distance_ms: 0.0 }),
        ];
        let review = target_review(PathBuf::from("a [Hard].osu"), &group_moments(&moments));
        let titles: Vec<_> = review.groups.iter().map(|g| (g.title, g.total, g.open)).collect();
        assert_eq!(titles, [("Doesn't fit", 0, true), ("Unmatched", 1, true), ("Overridden", 0, false), ("On slider body", 0, false), ("Matched", 1, false)]);
        let row = &review.groups[1].rows[0];
        assert_eq!((row.time_ms, row.time.as_str(), row.reason.as_str()), (1500.0, "00:01.500", "Nearest object is 6 ms away"));
    }

    #[test]
    fn a_moment_before_zero_shows_its_minus_sign() {
        let g = group("Unmatched", true, &[at(-250.0, MomentOutcome::NoTarget)]);
        assert_eq!((g.rows[0].time_ms, g.rows[0].time.as_str()), (-250.0, "-00:00.250"));
    }

    #[test]
    fn rows_rebuild_only_for_a_different_preview() {
        let mut list = ReviewList::default();
        let mut builds = 0;
        for id in [Some(1), Some(1), Some(2), None, None, Some(2)] {
            list.rebuild_for(id, || {
                builds += 1;
                Vec::new()
            });
        }
        assert_eq!(builds, 3, "built for 1, 2 and again for 2 after None; None itself builds nothing");
    }

    #[test]
    fn a_group_keeps_at_most_max_rows_but_counts_them_all() {
        let moments: Vec<_> = (0..MAX_ROWS + 5).map(|i| at(i as f64, MomentOutcome::NoTarget)).collect();
        let g = group("Unmatched", true, &moments);
        assert_eq!((g.rows.len(), g.total), (MAX_ROWS, MAX_ROWS + 5));
    }
}
