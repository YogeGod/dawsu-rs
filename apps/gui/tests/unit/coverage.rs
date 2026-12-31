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
    let cases: Value = serde_json::from_str(include_str!("../../src/cases/coverage.json")).unwrap();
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
            let counts =
                dawsu_application::CoverageSummary { matched: 5, empty: s.empty, fallback_covered: 2, orphaned: s.orphaned, total_objects: 9, fallback_active };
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
