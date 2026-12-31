use super::*;
use crate::test_hits::pt;
use CurveKind::{Linear, Step};

fn env(points: &[(i64, u32)]) -> VolumeEnvelope {
    VolumeEnvelope::new(points.iter().map(|&(t, v)| pt(t, v, Linear)).collect())
}

fn rows(list: &[(&str, VolumeEnvelope)]) -> BTreeMap<String, VolumeEnvelope> {
    list.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect()
}

fn vols(env: &VolumeEnvelope) -> Vec<(i64, u32)> {
    env.points.iter().map(|p| (p.time_ms, p.volume)).collect()
}

fn add(time_ms: i64, volume: u32) -> CurveEdit {
    CurveEdit::Add { time_ms, volume, curve: Linear }
}

#[test]
fn group_off_edits_only_the_source() {
    let mut curves = rows(&[("easy", env(&[(0, 50), (1000, 50)])), ("hard", env(&[(0, 80), (1000, 80)]))]);
    apply_group(add(500, 30), "hard", &mut curves, None);
    assert_eq!(vols(&curves["hard"]), vec![(0, 80), (500, 30), (1000, 80)]);
    assert_eq!(vols(&curves["easy"]), vec![(0, 50), (1000, 50)]);

    apply_group(CurveEdit::Clear, "hard", &mut curves, None);
    assert!(curves["hard"].is_empty());
    assert_eq!(vols(&curves["easy"]), vec![(0, 50), (1000, 50)]);
}

#[test]
fn absolute_gives_identical_curves() {
    let mut curves = rows(&[("easy", env(&[(0, 50), (2000, 40)])), ("hard", env(&[(0, 80), (1000, 80)])), ("empty", VolumeEnvelope::default())]);
    apply_group(add(500, 30), "hard", &mut curves, Some(GroupMode::Absolute));
    let expected = vec![(0, 80), (500, 30), (1000, 80)];
    for env in curves.values() {
        assert_eq!(vols(env), expected);
    }
    assert_eq!(curves["easy"], curves["hard"]);
    assert_eq!(curves["empty"], curves["hard"]);

    apply_group(CurveEdit::Move { from_ms: 500, to_ms: 700, volume: 3 }, "hard", &mut curves, Some(GroupMode::Absolute));
    for env in curves.values() {
        assert_eq!(vols(env), vec![(0, 80), (700, 6), (1000, 80)]);
    }
}

#[test]
fn relative_keeps_the_db_offset_between_rows() {
    // Expert 80 -> 40 at 500 (r = 0.5, -6 dB); Easy 60 -> 30 and Normal 20 -> 10 at 500.
    let mut curves = rows(&[("easy", env(&[(0, 60), (1000, 60)])), ("normal", env(&[(0, 20), (1000, 20)])), ("expert", env(&[(0, 80), (1000, 80)]))]);
    apply_group(add(500, 40), "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(vols(&curves["expert"]), vec![(0, 80), (500, 40), (1000, 80)]);
    assert_eq!(vols(&curves["easy"]), vec![(0, 60), (500, 30), (1000, 60)]);
    assert_eq!(vols(&curves["normal"]), vec![(0, 20), (500, 10), (1000, 20)]);
    // The ratio between rows at the edited time is the same before and after the edit.
    let before = 60.0 / 80.0;
    let after = curves["easy"].at(500.0) / curves["expert"].at(500.0);
    assert!((before - after).abs() < 1e-9);
}

#[test]
fn relative_edit_outside_row_span_leaves_row_unchanged() {
    let easy = env(&[(1000, 60), (2000, 60)]);
    let mut curves = rows(&[("easy", easy.clone()), ("expert", env(&[(0, 80), (3000, 80)]))]);
    apply_group(add(500, 40), "expert", &mut curves, Some(GroupMode::Relative));
    apply_group(add(2500, 40), "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(curves["easy"], easy);
    assert_eq!(vols(&curves["expert"]), vec![(0, 80), (500, 40), (2500, 40), (3000, 80)]);
    // The span ends are inside: Expert reads 40 at 1000, so 20 is r = 0.5.
    apply_group(add(1000, 20), "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(vols(&curves["easy"]), vec![(1000, 30), (2000, 60)]);
    // The span's last point is inside too; one past it is outside.
    apply_group(add(2001, 20), "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(vols(&curves["easy"]), vec![(1000, 30), (2000, 60)]);
    let expert_at_end = curves["expert"].at(2000.0);
    apply_group(add(2000, 20), "expert", &mut curves, Some(GroupMode::Relative));
    let expected = clamp_level(60.0 * 20.0 / expert_at_end);
    assert_eq!(vols(&curves["easy"]), vec![(1000, 30), (2000, expected)]);
}

/// An edit with nothing to act on on the source (no source row, or no point at its time)
/// changes no row, in every mode; Absolute never copies the unchanged source over the rest.
#[test]
fn an_edit_on_a_missing_source_point_changes_no_row() {
    let start = rows(&[("easy", env(&[(0, 50), (2000, 40)])), ("hard", env(&[(0, 80), (1000, 80)]))]);
    let edits = [CurveEdit::Move { from_ms: 500, to_ms: 700, volume: 30 }, CurveEdit::Remove { time_ms: 500 }, CurveEdit::Toggle { time_ms: 500 }];
    for group in [None, Some(GroupMode::Absolute), Some(GroupMode::Relative)] {
        for edit in edits {
            for source in ["hard", "missing"] {
                let mut curves = start.clone();
                apply_group(edit, source, &mut curves, group);
                assert_eq!(curves, start, "{group:?} {edit:?} on {source}");
            }
        }
    }
}

#[test]
fn absolute_clear_on_a_missing_source_row_clears_every_row() {
    let mut curves = rows(&[("easy", env(&[(0, 50), (2000, 40)])), ("hard", env(&[(0, 80), (1000, 80)]))]);
    apply_group(CurveEdit::Clear, "missing", &mut curves, Some(GroupMode::Absolute));
    assert!(curves.values().all(VolumeEnvelope::is_empty), "{curves:?}");
    assert!(!curves.contains_key("missing"));
}

#[test]
fn relative_vertical_drag_scales_every_row_at_that_time() {
    let mut curves = rows(&[("hard", env(&[(0, 80), (500, 40), (1000, 80)])), ("easy", env(&[(0, 40), (500, 20), (1000, 40)]))]);
    let edit = CurveEdit::Move { from_ms: 500, to_ms: 500, volume: 80 };
    apply_group(edit, "hard", &mut curves, Some(GroupMode::Relative));
    assert_eq!(vols(&curves["hard"]), vec![(0, 80), (500, 80), (1000, 80)]);
    assert_eq!(vols(&curves["easy"]), vec![(0, 40), (500, 40), (1000, 40)]);
}

#[test]
fn relative_move_onto_a_rows_own_point_and_rule_2_takes_the_moved_kind() {
    let hard = VolumeEnvelope::new(vec![pt(0, 80, Linear), pt(500, 40, Step), pt(1000, 80, Linear)]);
    let mut curves = rows(&[
        ("hard", hard.clone()),
        // Points at both `from` and `to`.
        ("both", env(&[(0, 40), (500, 20), (700, 30), (1000, 40)])),
        // No point at `from`: rule 2 adds one at `to`.
        ("plain", env(&[(0, 40), (1000, 40)])),
    ]);
    let r = 60.0 / hard.at(700.0);
    let edit = CurveEdit::Move { from_ms: 500, to_ms: 700, volume: 60 };
    apply_group(edit, "hard", &mut curves, Some(GroupMode::Relative));
    assert_eq!(curves["hard"].points[1], pt(700, 60, Step), "the moved point keeps its kind");
    // `both`: its own point at 500 moves onto 700, replacing the one there, read before the move.
    assert_eq!(vols(&curves["both"]), vec![(0, 40), (700, clamp_level(30.0 * r)), (1000, 40)]);
    assert_eq!(curves["both"].points[1].curve, Linear, "a row's own point keeps its own kind");
    // `plain`: a new point at 700 takes the moved point's Step kind.
    assert_eq!(curves["plain"].points[1], pt(700, clamp_level(40.0 * r), Step));
}

#[test]
fn relative_leaves_rows_without_points_unchanged() {
    let mut curves = rows(&[("easy", VolumeEnvelope::default()), ("expert", env(&[(0, 80), (1000, 80)]))]);
    apply_group(add(500, 40), "expert", &mut curves, Some(GroupMode::Relative));
    assert!(curves["easy"].is_empty());
    let edit = CurveEdit::Move { from_ms: 500, to_ms: 600, volume: 20 };
    apply_group(edit, "expert", &mut curves, Some(GroupMode::Relative));
    assert!(curves["easy"].is_empty());
    assert_eq!(vols(&curves["expert"]), vec![(0, 80), (600, 20), (1000, 80)]);
}

#[test]
fn relative_source_without_points_uses_100_as_old_level() {
    // Source empty: old = 100, so 50 is r = 0.5; Easy 60 -> 30 at 500.
    let mut curves = rows(&[("easy", env(&[(0, 60), (1000, 60)])), ("expert", VolumeEnvelope::default())]);
    apply_group(add(500, 50), "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(vols(&curves["expert"]), vec![(500, 50)]);
    assert_eq!(vols(&curves["easy"]), vec![(0, 60), (500, 30), (1000, 60)]);

    // A source row missing from the map is the same as an empty one.
    let mut curves = rows(&[("easy", env(&[(0, 60), (1000, 60)]))]);
    apply_group(add(500, 50), "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(vols(&curves["expert"]), vec![(500, 50)]);
    assert_eq!(vols(&curves["easy"]), vec![(0, 60), (500, 30), (1000, 60)]);
}

#[test]
fn relative_move_keeps_offset_at_destination() {
    // Expert ramp 80 -> 40 over 0..1000 with a point at 200; at 600 the source reads 56.
    // Move 200 -> 600 at 28: r = 28 / 56 = 0.5, taken before the move.
    let mut curves = rows(&[
        ("easy", VolumeEnvelope::new(vec![pt(0, 60, Linear), pt(200, 60, Step), pt(1000, 60, Linear)])),
        ("normal", env(&[(0, 40), (1000, 40)])),
        ("expert", env(&[(0, 80), (200, 72), (1000, 40)])),
    ]);
    assert_eq!(curves["expert"].at(600.0), 56.0);
    let edit = CurveEdit::Move { from_ms: 200, to_ms: 600, volume: 28 };
    apply_group(edit, "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(vols(&curves["expert"]), vec![(0, 80), (600, 28), (1000, 40)]);
    // Easy had a point at 200 (Step): it moves to 600 with 60 * 0.5 and keeps its kind.
    assert_eq!(curves["easy"].points, vec![pt(0, 60, Linear), pt(600, 30, Step), pt(1000, 60, Linear)]);
    // Normal had no point at 200: Add at 600 with 40 * 0.5.
    assert_eq!(vols(&curves["normal"]), vec![(0, 40), (600, 20), (1000, 40)]);
}

#[test]
fn relative_move_from_inside_to_outside_row_span_moves_that_rows_point() {
    let mut curves =
        rows(&[("easy", env(&[(0, 60), (500, 60), (1000, 60)])), ("normal", env(&[(0, 40), (1000, 40)])), ("expert", env(&[(0, 80), (500, 80), (3000, 80)]))]);
    let edit = CurveEdit::Move { from_ms: 500, to_ms: 2000, volume: 40 };
    apply_group(edit, "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(vols(&curves["expert"]), vec![(0, 80), (2000, 40), (3000, 80)]);
    // Easy's own point moves out of its old span; at 2000 Easy held 60, so 60 * 0.5.
    assert_eq!(vols(&curves["easy"]), vec![(0, 60), (1000, 60), (2000, 30)]);
    // Normal has no point at 500 and 2000 is outside its span: unchanged.
    assert_eq!(vols(&curves["normal"]), vec![(0, 40), (1000, 40)]);
}

#[test]
fn relative_only_adds_points_at_edited_time() {
    let mut curves = rows(&[("easy", env(&[(0, 60), (300, 50), (1000, 60)])), ("expert", env(&[(0, 80), (1000, 80)]))]);
    apply_group(add(500, 40), "expert", &mut curves, Some(GroupMode::Relative));
    // Easy at 500 reads 50 + (60 - 50) * 200 / 700, about 52.857; times 0.5 rounds to 26.
    assert_eq!(vols(&curves["easy"]), vec![(0, 60), (300, 50), (500, 26), (1000, 60)]);

    // A point already at the edited time is replaced and keeps its kind.
    let mut curves =
        rows(&[("easy", VolumeEnvelope::new(vec![pt(0, 60, Linear), pt(500, 60, Step), pt(1000, 60, Linear)])), ("expert", env(&[(0, 80), (1000, 80)]))]);
    let edit = CurveEdit::Add { time_ms: 500, volume: 40, curve: Linear };
    apply_group(edit, "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(curves["easy"].points, vec![pt(0, 60, Linear), pt(500, 30, Step), pt(1000, 60, Linear)]);

    // A new point takes the edit's kind.
    let mut curves = rows(&[("easy", env(&[(0, 60), (1000, 60)])), ("expert", env(&[(0, 80), (1000, 80)]))]);
    let edit = CurveEdit::Add { time_ms: 500, volume: 40, curve: Step };
    apply_group(edit, "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(curves["easy"].points, vec![pt(0, 60, Linear), pt(500, 30, Step), pt(1000, 60, Linear)]);
}

#[test]
fn relative_clamps_to_six_and_hundred() {
    let mut curves = rows(&[("easy", env(&[(0, 10), (1000, 10)])), ("hard", env(&[(0, 80), (1000, 80)])), ("expert", env(&[(0, 50), (1000, 50)]))]);
    // r = 100 / 50 = 2: Hard 80 * 2 = 160 is clamped to 100; Easy 20.
    apply_group(add(500, 100), "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(vols(&curves["hard"]), vec![(0, 80), (500, 100), (1000, 80)]);
    assert_eq!(vols(&curves["easy"]), vec![(0, 10), (500, 20), (1000, 10)]);
    // r = 10 / 100 = 0.1: Easy 20 * 0.1 = 2 is clamped to 6.
    apply_group(add(500, 10), "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(vols(&curves["easy"]), vec![(0, 10), (500, 6), (1000, 10)]);
    assert_eq!(vols(&curves["hard"]), vec![(0, 80), (500, 10), (1000, 80)]);
    // The source's own value is clamped too, in every mode.
    apply_group(add(700, 1), "expert", &mut curves, Some(GroupMode::Relative));
    apply_group(add(800, 250), "expert", &mut curves, None);
    let expert = &curves["expert"];
    assert_eq!(vols(expert), vec![(0, 50), (500, 10), (700, 6), (800, 100), (1000, 50)]);
    for env in curves.values() {
        assert!(env.points.iter().all(|p| (6..=100).contains(&p.volume)), "{env:?}");
    }
}

#[test]
fn remove_and_toggle_skip_rows_without_that_point() {
    let mut curves =
        rows(&[("easy", env(&[(0, 60), (500, 50), (1000, 60)])), ("normal", env(&[(0, 40), (1000, 40)])), ("expert", env(&[(0, 80), (500, 40), (1000, 80)]))]);
    let normal = curves["normal"].clone();
    apply_group(CurveEdit::Toggle { time_ms: 500 }, "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(curves["expert"].points[1].curve, Step);
    assert_eq!(curves["easy"].points[1].curve, Step);
    assert_eq!(curves["normal"], normal);

    apply_group(CurveEdit::Remove { time_ms: 500 }, "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(vols(&curves["expert"]), vec![(0, 80), (1000, 80)]);
    assert_eq!(vols(&curves["easy"]), vec![(0, 60), (1000, 60)]);
    assert_eq!(curves["normal"], normal);
}

#[test]
fn absolute_clamps_a_loaded_point_under_six_on_every_row() {
    // A loaded curve can hold 5 % (MIN_ENVELOPE_VOLUME); the Absolute copy writes it as 6.
    let mut curves = rows(&[("easy", env(&[(0, 60), (1000, 60)])), ("expert", env(&[(0, 5), (1000, 80)]))]);
    assert_eq!(curves["expert"].points[0].volume, 5);
    apply_group(add(500, 40), "expert", &mut curves, Some(GroupMode::Absolute));
    for env in curves.values() {
        assert_eq!(vols(env), vec![(0, 6), (500, 40), (1000, 80)]);
        assert_eq!(env.at(0.0), 6.0);
    }
}

#[test]
fn absolute_remove_and_toggle_reach_every_row() {
    let mut curves = rows(&[("easy", env(&[(0, 60), (1000, 60)])), ("normal", VolumeEnvelope::default()), ("expert", env(&[(0, 80), (500, 40), (1000, 80)]))]);
    let mode = Some(GroupMode::Absolute);
    apply_group(CurveEdit::Toggle { time_ms: 500 }, "expert", &mut curves, mode);
    let expected = vec![pt(0, 80, Linear), pt(500, 40, Step), pt(1000, 80, Linear)];
    for env in curves.values() {
        assert_eq!(env.points, expected);
    }
    apply_group(CurveEdit::Remove { time_ms: 500 }, "expert", &mut curves, mode);
    for env in curves.values() {
        assert_eq!(vols(env), vec![(0, 80), (1000, 80)]);
    }
}

#[test]
fn relative_move_reads_ratio_and_targets_before_the_move() {
    // Non-collinear curves: removing the point at 200 changes `at(600)` on Expert and Easy.
    // Expert at 600 before the move: 40 + 40 * 0.5 = 60, so 30 is r = 0.5 (after: 80, 0.375).
    let mut curves =
        rows(&[("easy", env(&[(0, 60), (200, 20), (1000, 60)])), ("normal", env(&[(0, 40), (1000, 80)])), ("expert", env(&[(0, 80), (200, 40), (1000, 80)]))]);
    assert_eq!(curves["expert"].at(600.0), 60.0);
    assert_eq!(curves["easy"].at(600.0), 40.0);
    let edit = CurveEdit::Move { from_ms: 200, to_ms: 600, volume: 30 };
    apply_group(edit, "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(vols(&curves["expert"]), vec![(0, 80), (600, 30), (1000, 80)]);
    // Easy's own point moves: 40 (read before the move) * 0.5.
    assert_eq!(vols(&curves["easy"]), vec![(0, 60), (600, 20), (1000, 60)]);
    // Normal has no point at 200: Add at 600 with 64 * 0.5.
    assert_eq!(vols(&curves["normal"]), vec![(0, 40), (600, 32), (1000, 80)]);
}

#[test]
fn relative_old_level_is_the_held_value_outside_the_source_span() {
    // Source holds 80 after its last point, so 40 at 3000 is r = 0.5 (not 40 / 100).
    let mut curves = rows(&[("easy", env(&[(0, 60), (4000, 60)])), ("expert", env(&[(1000, 80), (2000, 80)]))]);
    apply_group(add(3000, 40), "expert", &mut curves, Some(GroupMode::Relative));
    assert_eq!(vols(&curves["expert"]), vec![(1000, 80), (2000, 80), (3000, 40)]);
    assert_eq!(vols(&curves["easy"]), vec![(0, 60), (3000, 30), (4000, 60)]);
}

#[test]
fn clear_clears_every_grouped_row() {
    for mode in [GroupMode::Absolute, GroupMode::Relative] {
        let mut curves = rows(&[("easy", env(&[(0, 60), (1000, 60)])), ("normal", VolumeEnvelope::default()), ("expert", env(&[(0, 80), (1000, 80)]))]);
        apply_group(CurveEdit::Clear, "expert", &mut curves, Some(mode));
        assert_eq!(curves.len(), 3);
        assert!(curves.values().all(VolumeEnvelope::is_empty), "{mode:?}");
    }
}

#[test]
fn volume_group_reads_no_audio() {
    let source = include_str!("../../../../crates/dawsu-hitsounding/src/volume_group.rs");
    let body = source.split("#[cfg(test)]").next().unwrap();
    for line in body.lines().map(str::trim).filter(|l| l.starts_with("use ")) {
        assert!(line.starts_with("use std::") || line.starts_with("use crate::volume_envelope::"), "volume_group may only use std and volume_envelope: {line}");
    }
}
