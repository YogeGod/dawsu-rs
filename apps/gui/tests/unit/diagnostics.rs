use super::*;
use dawsu_application::preview_diff::RibbonBucket;
use serde_json::Value;

/// R-UX-SHAREDBASE-SETS L4: Fix on an issue away from the playhead moves the playhead there first.
#[test]
fn fix_targets_the_issue_under_the_playhead_else_seeks_to_the_first_fixable() {
    let point = |time: f64, fixable: bool| crate::problems::Point { time, kind: "empty", label: String::new(), fixable };
    let points = [point(500.0, false), point(1000.0, true), point(9000.0, true)];
    let at = |now: f64| fix_target(&points, now).map(|(p, seek)| (p.time, seek));
    assert_eq!(at(9000.0), Some((9000.0, false)), "under the playhead: fix in place");
    assert_eq!(at(500.0), Some((1000.0, true)), "the issue under the playhead cannot be fixed: go to the first that can");
    assert_eq!(at(20_000.0), Some((1000.0, true)), "off screen: seek first");
    assert_eq!(fix_target(&points[..1], 500.0).map(|(p, _)| p.time), None);
}

#[test]
fn the_ribbon_helpers_equal_the_recorded_js() {
    let c: Value = serde_json::from_str(include_str!("../../src/cases/diff-ribbon.json")).unwrap();
    assert_eq!(c["height"].as_f64().unwrap() as f32, RIBBON_HEIGHT);
    assert_eq!(c["max"].as_u64().unwrap() as usize, MAX_ROWS);
    for x in c["rects"].as_array().unwrap() {
        let got: Vec<(f64, f64)> =
            row_rects(x[0].as_u64().unwrap() as usize, x[1].as_f64().unwrap() as f32).iter().map(|&(y, h)| (f64::from(y), f64::from(h))).collect();
        let want: Vec<(f64, f64)> = x[2].as_array().unwrap().iter().map(|r| (r[1].as_f64().unwrap(), r[2].as_f64().unwrap())).collect();
        assert_eq!(got, want, "{x}");
    }
    for x in c["summaries"].as_array().unwrap() {
        let status = match x[1].as_str().unwrap() {
            "unsupported_mode" => PreviewDiffStatus::UnsupportedMode { mode: 3 },
            "unreadable" => PreviewDiffStatus::Unreadable { message: "io".into() },
            _ => PreviewDiffStatus::Ready,
        };
        let buckets = x[2]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| RibbonBucket { matched: b[0].as_u64().unwrap() as u16, unmatched: b[1].as_u64().unwrap() as u16, silent: 0 })
            .collect();
        let row = DiffRibbonRow { path: PathBuf::new(), version: x[0].as_str().unwrap().into(), status, buckets };
        assert_eq!(summary(&row), x[3].as_str().unwrap());
    }
}

#[test]
fn overview_diagnostics_bar_stays_strictly_within_header_cell_with_1058_issues() {
    let points: Vec<crate::problems::Point> =
        (0..1058).map(|i| crate::problems::Point { time: i as f64 * 100.0, kind: "empty", label: "Empty object".into(), fixable: true }).collect();
    let many = crate::problems::Diagnostics { problem_count: 0, orphaned_count: 0, empty_count: points.len(), points };
    let clear = crate::problems::Diagnostics::default();
    let fix = Some(FixInfo { time: 0.0, kind: "empty", seek: false });

    for (case, diag, fix_info, width, siblings) in [
        ("1058 issues @ 248px", &many, fix, 248.0_f32, 3usize),
        ("1058 issues @ 200px", &many, fix, 200.0_f32, 3usize),
        ("1058 issues @ 170px", &many, fix, 170.0_f32, 3usize),
        ("all clear @ 248px", &clear, None, 248.0_f32, 3usize),
        ("all clear @ 200px", &clear, None, 200.0_f32, 3usize),
    ] {
        let cell = egui::Rect::from_min_size(egui::pos2(0.0, 600.0), egui::vec2(width, 45.0));
        let ctx = egui::Context::default();
        let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0))), ..Default::default() };
        let mut outcome = BarOutcome::default();
        let mut out = ctx.run_ui(raw, |ui| {
            outcome = render_overview_bar(ui, cell, diag, BarState { fix: fix_info, siblings, ribbon_open: false, busy: false });
        });
        out.textures_delta.clear();

        assert!(!outcome.widget_rects.is_empty(), "{case}: expected widgets inside header cell");
        if !diag.points.is_empty() {
            for needed in ["badge", "prev", "next", "fix"] {
                assert!(outcome.widget_rects.iter().any(|(name, _)| *name == needed), "{case}: missing {needed} control in {:?}", outcome.widget_rects);
            }
        }
        for (name, rect) in &outcome.widget_rects {
            assert!(rect.left() >= cell.left() && rect.right() <= cell.right(), "{case}: widget {name} rect {rect:?} overflowed cell {cell:?}");
        }
        for cs in &out.shapes {
            assert!(cs.clip_rect.right() <= cell.right() + 0.01, "{case}: clip rect {:?} overflowed cell right {}", cs.clip_rect, cell.right());
            let bb = cs.shape.visual_bounding_rect();
            if bb.is_positive() {
                assert!(bb.right() <= cell.right() + 0.01 && bb.left() >= cell.left() - 0.01, "{case}: painted shape {bb:?} overflowed cell {cell:?}");
            }
        }
    }
}
