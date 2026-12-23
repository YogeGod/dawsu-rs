//! The Inspector's Coverage review (MAP.md W5-1, Tauri `lib/coverageReview.js` and
//! `CoverageReview.svelte`): every object edge with no hitsound and every hit with no object, as a
//! list to filter and step through. Worked out from the scene's moments on every frame, as Tauri
//! does, so it never waits on the editor.

use dawsu_application::view::SceneSnapshot;
use eframe::egui::{self, RichText};

/// `MAX_VISIBLE_ROWS`: the list shows at most this many rows; N and Shift+N still step through all.
pub const MAX_VISIBLE_ROWS: usize = 200;
/// `STEP_EPSILON_MS`: an issue this close to the playhead is the one under it.
const STEP_EPSILON_MS: f64 = 0.5;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Filter {
    #[default]
    All,
    Empty,
    Orphaned,
    SetsMerged,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Issue {
    /// An object edge with no hitsound (`empty`), else hits where no object is (`orphaned`).
    pub empty: bool,
    pub time: f64,
    pub hit_count: usize,
    /// The moment's place in the list, which with the kind makes the Tauri row id.
    pub index: usize,
}

impl Issue {
    /// `coverageIssueLabel`.
    pub fn label(&self) -> String {
        match (self.empty, self.hit_count) {
            (true, _) => "Empty object".into(),
            (false, n) if n > 1 => format!("Orphaned · {n} hits"),
            _ => "Orphaned hit".into(),
        }
    }

    /// The row's time: the clock, with a minus sign before the lead-in.
    pub fn clock(&self) -> String {
        format!("{}{}", if self.time < 0.0 { "−" } else { "" }, crate::transport::clock(self.time.abs()))
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub matched: usize,
    pub empty: usize,
    pub orphaned: usize,
    pub total_objects: usize,
    pub issues: Vec<Issue>,
}

/// `analyzeCoverage`: each moment is its time, whether an object edge is there, and its hit count.
pub fn analyze(moments: &[(f64, bool, usize)]) -> Summary {
    let mut summary = Summary::default();
    for (index, &(time, on_object, hit_count)) in moments.iter().enumerate() {
        match (on_object, hit_count) {
            (true, 0) => {
                summary.empty += 1;
                summary.issues.push(Issue { empty: true, time, hit_count, index });
            }
            (true, _) => summary.matched += 1,
            (false, 0) => {}
            (false, _) => {
                summary.orphaned += 1;
                summary.issues.push(Issue { empty: false, time, hit_count, index });
            }
        }
    }
    // A stable sort by time, as JS sorts.
    summary.issues.sort_by(|a, b| a.time.total_cmp(&b.time));
    summary.total_objects = summary.matched + summary.empty;
    summary
}

/// `normalizeCoverage`: the editor's counts with the issues worked out here; while the fallback
/// sample covers empty objects, they are no longer issues.
pub fn normalize(counts: &dawsu_application::CoverageSummary, moments: &[(f64, bool, usize)]) -> Summary {
    let local = analyze(moments);
    Summary {
        matched: counts.matched,
        empty: counts.empty,
        orphaned: counts.orphaned,
        total_objects: counts.total_objects,
        issues: local.issues.into_iter().filter(|i| !(counts.fallback_active && i.empty)).collect(),
    }
}

/// `filterCoverageIssues`.
pub fn filter(issues: &[Issue], filter: Filter) -> Vec<Issue> {
    issues
        .iter()
        .copied()
        .filter(|i| match filter {
            Filter::All => true,
            Filter::Empty => i.empty,
            Filter::Orphaned => !i.empty,
            Filter::SetsMerged => false,
        })
        .collect()
}

pub fn step_merge_time(merges: &[dawsu_application::set_merges::SetMergeInfo], playhead_ms: f64, forward: bool) -> Option<f64> {
    let mut times: Vec<f64> = merges.iter().map(|m| m.time_ms).collect();
    times.sort_by(f64::total_cmp);
    times.dedup_by(|a, b| a.round() as i64 == b.round() as i64);
    if forward {
        times.iter().copied().find(|&t| t > playhead_ms + STEP_EPSILON_MS).or_else(|| times.first().copied())
    } else {
        times.iter().rev().copied().find(|&t| t < playhead_ms - STEP_EPSILON_MS).or_else(|| times.last().copied())
    }
}

/// `stepCoverageIssue`: the next issue after the playhead (or the one before it), wrapping round.
pub fn step(issues: &[Issue], playhead_ms: f64, forward: bool) -> Option<Issue> {
    if forward {
        issues.iter().find(|i| i.time > playhead_ms + STEP_EPSILON_MS).or(issues.first()).copied()
    } else {
        issues.iter().rev().find(|i| i.time < playhead_ms - STEP_EPSILON_MS).or(issues.last()).copied()
    }
}

/// `activeCoverageIssueId`: the issue under the playhead, the nearest one (the later on a tie).
pub fn active(issues: &[Issue], playhead_ms: f64) -> Option<Issue> {
    let mut best = None;
    let mut best_distance = STEP_EPSILON_MS;
    for issue in issues {
        let distance = (issue.time - playhead_ms).abs();
        if distance <= best_distance {
            best_distance = distance;
            best = Some(*issue);
        }
    }
    best
}

/// The moments as `analyze` takes them, from the scene.
pub fn moments(scene: &SceneSnapshot) -> Vec<(f64, bool, usize)> {
    scene.moments.times().zip(scene.moments.hits_by_time()).map(|((time, on_object), (_, _, hits))| (time, on_object, hits.count())).collect()
}

/// N or Shift+N: jumps the playhead to the next or previous issue in the filter. Tauri steps
/// through every issue the moments give, the fallback's empty objects too.
pub fn step_playhead(app: &mut dawsu_application::Application, scene: &SceneSnapshot, chosen: Filter, forward: bool) {
    let effective = if chosen == Filter::SetsMerged && !app.preferences().show_set_merges { Filter::All } else { chosen };
    if effective == Filter::SetsMerged {
        let merges = app.set_merges();
        if let Some(time_ms) = step_merge_time(&merges, app.position_ms(), forward) {
            app.seek(time_ms);
        }
        return;
    }
    let issues = filter(&analyze(&moments(scene)).issues, effective);
    if let Some(issue) = step(&issues, app.position_ms(), forward) {
        app.seek(issue.time);
    }
}

/// The Coverage section's badge beside its "Coverage" title: "N things to check", as the chord
/// check says it, so it neither repeats the title nor reads like the Objects bar's "N issues",
/// which also counts conflicts and is a different number.
pub fn badge_text(count: usize) -> String {
    match count {
        0 => "All clear".into(),
        1 => "1 thing to check".into(),
        n => format!("{n} things to check"),
    }
}

/// The Inspector's Coverage section: a badge, the counts, the filter chips, Prev and Next, and the
/// issues (the one under the playhead marked); a row moves the playhead to its issue.
pub fn show(ui: &mut egui::Ui, app: &mut dawsu_application::Application, scene: &SceneSnapshot, chosen: &mut Filter) {
    let p = &crate::theme::palette();
    let summary = normalize(&scene.coverage, &moments(scene));
    let count = summary.issues.len();
    let badge = RichText::new(badge_text(count)).color(if count == 0 { p.play } else { p.warning });
    let tip = format!("{} covered, {} empty, {} orphaned", summary.matched, summary.empty, summary.orphaned);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), ui.make_persistent_id("coverage-review"), false);
    let header = ui
        .horizontal(|ui| {
            let gap = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, 0.0);
            state.show_toggle_button(ui, crate::controls::fold_arrow);
            ui.spacing_mut().item_spacing.x = gap;
            ui.label("Coverage");
            // The badge sits on the header line, as Tauri's does.
            ui.label(badge).on_hover_text(tip);
        })
        .response;
    state.show_body_indented(&header, ui, |ui| {
        let show_merges = app.preferences().show_set_merges;
        if !show_merges && *chosen == Filter::SetsMerged {
            *chosen = Filter::All;
        }
        let merges = if show_merges { app.set_merges() } else { Vec::new() };
        let fallback = if scene.coverage.fallback_covered > 0 { format!(" (+{} fallback)", scene.coverage.fallback_covered) } else { String::new() };
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("Covered{fallback} {}", summary.matched));
            ui.label(RichText::new(format!("Empty {}", summary.empty)).color(p.warning));
            ui.label(format!("Orphaned {}", summary.orphaned));
        });
        let labels = [
            format!("All issues ({count})"),
            format!("Empty ({})", summary.empty),
            format!("Orphaned ({})", summary.orphaned),
            format!("Sets merged ({})", merges.len()),
        ];
        let filters = [Filter::All, Filter::Empty, Filter::Orphaned, Filter::SetsMerged];
        let choices: Vec<_> = filters.into_iter().zip(&labels).map(|(filter, label)| (filter, label.as_str(), "")).collect();
        let choices = if show_merges { &choices[..] } else { &choices[..3] };
        crate::controls::pick_value(ui, crate::controls::Pick::SMALL.wrapped(), chosen, choices);
        let playhead = app.position_ms();
        if *chosen == Filter::SetsMerged {
            ui.horizontal(|ui| {
                let any = !merges.is_empty();
                if crate::controls::add_enabled(ui, any, egui::Button::new("Prev")).on_hover_text("Previous sample-set merge (Shift+N)").clicked()
                    && let Some(time_ms) = step_merge_time(&merges, playhead, false)
                {
                    app.seek(time_ms);
                }
                if crate::controls::add_enabled(ui, any, egui::Button::new("Next")).on_hover_text("Next sample-set merge (N)").clicked()
                    && let Some(time_ms) = step_merge_time(&merges, playhead, true)
                {
                    app.seek(time_ms);
                }
            });
            let rows = &merges[..merges.len().min(MAX_VISIBLE_ROWS)];
            if rows.is_empty() {
                ui.label(RichText::new("No sample-set merges.").weak());
            }
            egui::ScrollArea::vertical().id_salt("coverage-merge-rows").max_height(220.0).show(ui, |ui| {
                for merge in rows {
                    let text = RichText::new(format!("{}    {}", crate::timeline_merges::format_merge_row(merge), crate::transport::clock(merge.time_ms)));
                    let is_current = (merge.time_ms - playhead).abs() <= STEP_EPSILON_MS;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("●").color(crate::timeline_merges::MERGE_AMBER));
                        if ui.selectable_label(is_current, text).clicked() {
                            app.seek(merge.time_ms);
                        }
                    });
                }
            });
            if merges.len() > rows.len() {
                ui.label(RichText::new(format!("Showing first {} of {}. Use N / Shift+N to step all.", rows.len(), merges.len())).weak());
            }
            return;
        }
        let filtered = filter(&summary.issues, *chosen);
        ui.horizontal(|ui| {
            let any = !filtered.is_empty();
            if crate::controls::add_enabled(ui, any, egui::Button::new("Prev")).on_hover_text("Previous coverage issue (Shift+N)").clicked()
                && let Some(issue) = step(&filtered, playhead, false)
            {
                app.seek(issue.time);
            }
            if crate::controls::add_enabled(ui, any, egui::Button::new("Next")).on_hover_text("Next coverage issue (N)").clicked()
                && let Some(issue) = step(&filtered, playhead, true)
            {
                app.seek(issue.time);
            }
        });
        let rows = &filtered[..filtered.len().min(MAX_VISIBLE_ROWS)];
        let current = active(rows, playhead);
        if rows.is_empty() {
            ui.label(
                RichText::new(match *chosen {
                    Filter::Empty => "No empty objects.",
                    Filter::Orphaned => "No orphaned hits.",
                    Filter::All => "All objects covered and no orphaned hits.",
                    Filter::SetsMerged => "No sample-set merges.",
                })
                .weak(),
            );
        }
        egui::ScrollArea::vertical().id_salt("coverage-rows").max_height(220.0).show(ui, |ui| {
            for issue in rows {
                let dot = if issue.empty { p.warning } else { p.accent_text() };
                let text = RichText::new(format!("{}    {}", issue.label(), issue.clock()));
                ui.horizontal(|ui| {
                    ui.label(RichText::new("●").color(dot));
                    if ui.selectable_label(current == Some(*issue), text).clicked() {
                        app.seek(issue.time);
                    }
                });
            }
        });
        if filtered.len() > rows.len() {
            ui.label(RichText::new(format!("Showing first {} of {}. Use N / Shift+N to step all.", rows.len(), filtered.len())).weak());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// R-UX-SHAREDBASE-SETS L5: the Coverage badge never reads like the Objects bar's issue count,
    /// and it does not repeat the "Coverage" title beside it (review R-S4 L3).
    #[test]
    fn the_coverage_badge_neither_repeats_its_title_nor_reads_like_the_issue_count() {
        assert_eq!([badge_text(0), badge_text(1), badge_text(3)], ["All clear", "1 thing to check", "3 things to check"]);
    }

    fn id(issue: &Issue) -> String {
        format!("{}:{}", if issue.empty { "empty" } else { "orphaned" }, issue.index)
    }

    #[test]
    fn coverage_review_equals_the_recorded_js() {
        let cases: Value = serde_json::from_str(include_str!("cases/coverage.json")).unwrap();
        let ids = |v: &Value| -> Vec<String> { v.as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect() };
        for c in cases.as_array().unwrap() {
            let moments: Vec<(f64, bool, usize)> =
                c["moments"].as_array().unwrap().iter().map(|m| (m[0].as_f64().unwrap(), m[1].as_bool().unwrap(), m[2].as_u64().unwrap() as usize)).collect();
            let s = analyze(&moments);
            assert_eq!(
                (s.matched, s.empty, s.orphaned, s.total_objects),
                (
                    c["matched"].as_u64().unwrap() as usize,
                    c["empty"].as_u64().unwrap() as usize,
                    c["orphaned"].as_u64().unwrap() as usize,
                    c["total"].as_u64().unwrap() as usize
                )
            );
            for (issue, want) in s.issues.iter().zip(c["issues"].as_array().unwrap()) {
                assert_eq!(issue.time, want[1].as_f64().unwrap());
                assert_eq!(issue.clock(), want[2].as_str().unwrap());
                assert_eq!(issue.hit_count as u64, want[3].as_u64().unwrap());
                assert_eq!(id(issue), want[4].as_str().unwrap());
                assert_eq!(issue.label(), want[5].as_str().unwrap());
            }
            assert_eq!(s.issues.len(), c["issues"].as_array().unwrap().len());
            for (fallback_active, want) in [false, true].into_iter().zip(c["normalized"].as_array().unwrap()) {
                let counts = dawsu_application::CoverageSummary {
                    matched: 5,
                    empty: s.empty,
                    fallback_covered: 2,
                    orphaned: s.orphaned,
                    total_objects: 9,
                    fallback_active,
                };
                assert_eq!(normalize(&counts, &moments).issues.iter().map(id).collect::<Vec<_>>(), ids(want));
            }
            for (f, want) in [Filter::All, Filter::Empty, Filter::Orphaned].into_iter().zip(c["filters"].as_array().unwrap()) {
                assert_eq!(filter(&s.issues, f).iter().map(id).collect::<Vec<_>>(), ids(want));
            }
            for v in c["visible"].as_array().unwrap() {
                let limit = v[0].as_u64().unwrap() as usize;
                let rows = &s.issues[..s.issues.len().min(limit)];
                assert_eq!(rows.iter().map(id).collect::<Vec<_>>(), ids(&v[1]));
                assert_eq!((s.issues.len() - rows.len()) as u64, v[2].as_u64().unwrap());
            }
            for x in c["steps"].as_array().unwrap() {
                let at = x[0].as_f64().unwrap();
                let opt = |v: &Value| v.as_str().map(str::to_string);
                assert_eq!(step(&s.issues, at, true).as_ref().map(id), opt(&x[1]), "next {at}");
                assert_eq!(step(&s.issues, at, false).as_ref().map(id), opt(&x[2]), "prev {at}");
                assert_eq!(active(&s.issues, at).as_ref().map(id), opt(&x[3]), "active {at}");
            }
        }
    }

    #[test]
    fn step_merge_time_steps_sorted_unique_timestamps_and_wraps() {
        use dawsu_application::set_merges::{SetMergeGroup, SetMergeInfo};
        use dawsu_foundation::SampleSet;
        use dawsu_hitsounding::MomentId;
        let merges = vec![
            SetMergeInfo { moment: MomentId(1), time_ms: 2000.0, group: SetMergeGroup::Additions, winning_set: SampleSet::Soft, lanes: Vec::new() },
            SetMergeInfo { moment: MomentId(0), time_ms: 1000.0, group: SetMergeGroup::Normal, winning_set: SampleSet::Normal, lanes: Vec::new() },
            SetMergeInfo { moment: MomentId(0), time_ms: 1000.0, group: SetMergeGroup::Additions, winning_set: SampleSet::Soft, lanes: Vec::new() },
        ];
        assert_eq!(step_merge_time(&merges, 0.0, true), Some(1000.0));
        assert_eq!(step_merge_time(&merges, 1000.0, true), Some(2000.0));
        assert_eq!(step_merge_time(&merges, 2000.0, true), Some(1000.0));
        assert_eq!(step_merge_time(&merges, 2000.0, false), Some(1000.0));
        assert_eq!(step_merge_time(&merges, 1000.0, false), Some(2000.0));
    }
}
