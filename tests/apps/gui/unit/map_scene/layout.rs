use super::*;
use eframe::egui::vec2;

fn at(width: f32, height: f32, rows: &[RowIn], q: f32) -> Layout {
    let overview = Rect::from_min_size(pos2(0.0, 52.0), vec2(width, height - 52.0));
    let list = Rect::from_min_size(pos2(0.0, 220.0), vec2(width, 158.0 + 66.0 + 84.0 + LIST_ROW_H * rows.len() as f32));
    let input = Inputs {
        list,
        overview,
        names_w: [names_width(width); 2],
        list_picture_h: 158.0,
        rows,
        row_height: None,
        sections_h: 16.0,
        strip: 1.0,
        side_w: 300.0,
        slot_h: 84.0,
    };
    layout(q, &input)
}

fn rows(n: usize) -> Vec<RowIn> {
    (0..n).map(|i| RowIn { lanes: 4 + i % 7, open: if i == n / 2 { 1.0 } else { 0.0 }, volume: 1.0 }).collect()
}

#[test]
fn nothing_overlaps_at_any_size_or_moment_and_the_last_row_can_be_reached() {
    for (width, height) in [(1024.0, 640.0), (1366.0, 768.0), (1600.0, 900.0), (2560.0, 1440.0)] {
        for n in [1, 2, 6, 20, 250] {
            for step in 0..=10 {
                let l = at(width, height, &rows(n), step as f32 / 10.0);
                let mut bands = vec![l.bar, l.picture, l.ruler, l.song, l.slot];
                bands.extend((0..n).map(|i| l.row(i, 0.0)));
                for pair in bands.windows(2) {
                    assert!(pair[0].bottom() <= pair[1].top() + 0.01, "{width}x{height}, {n} rows, step {step}: {pair:?}");
                    assert!(pair.iter().all(|r| r.width() > 0.0 && r.height() >= 0.0));
                }
                assert!(l.rows.iter().all(|r| r.volume_h >= 0.0 && r.volume_h < r.h));
                assert!(l.picture.expand(0.01).contains_rect(l.strip), "the strip covers the foot of the picture, it moves nothing");
                assert!(l.side.left() >= l.rows_view.right() - 0.01 && l.rows_view.bottom() <= l.info.top() + 0.01);
                assert!(l.rows_view.right() - l.time_left() > 300.0, "{width}: the lanes keep room beside the names and the differences");
            }
        }
    }

    // A normal mapset fits, a huge one scrolls.
    let fits = at(1600.0, 900.0, &rows(6), 1.0);
    assert_eq!(fits.overflow(), 0.0);
    assert!(fits.row(5, 0.0).bottom() <= fits.rows_view.bottom());
    let huge = at(1600.0, 900.0, &rows(250), 1.0);
    assert!(huge.overflow() > 0.0);
    assert!((huge.rows[0].h - ROW_MIN).abs() < 0.01, "folded rows stop shrinking");
    assert!(huge.row(249, huge.overflow()).bottom() <= huge.rows_view.bottom(), "the last row can be reached");
}

#[test]
fn a_set_row_height_wins_over_the_fitted_one() {
    let r = rows(3);
    let overview = Rect::from_min_size(pos2(0.0, 52.0), vec2(1600.0, 848.0));
    let input = Inputs {
        list: overview,
        overview,
        names_w: [460.0; 2],
        list_picture_h: 158.0,
        rows: &r,
        row_height: Some(120.0),
        sections_h: 0.0,
        strip: 0.0,
        side_w: 0.0,
        slot_h: 0.0,
    };
    assert_eq!(layout(1.0, &input).rows[0].h, 120.0);
}

#[test]
fn a_time_zoom_keeps_the_shared_moment_in_place() {
    let (whole, part) = (Window { start_ms: 0.0, span_ms: 240_000.0 }, Window { start_ms: 100_000.0, span_ms: 8_000.0 });
    // The moment both windows show at the same fraction of their width.
    let f = (part.start_ms - whole.start_ms) / (whole.span_ms - part.span_ms);
    let fixed = whole.start_ms + f * whole.span_ms;
    for step in 0..=20 {
        let w = whole.towards(part, step as f32 / 20.0);
        assert!(((fixed - w.start_ms) / w.span_ms - f).abs() < 1e-6, "step {step}: {w:?}");
    }
    assert_eq!(whole.towards(part, 0.0), whole);
    let end = whole.towards(part, 1.0);
    assert!((end.start_ms - part.start_ms).abs() < 1e-6 && (end.span_ms - part.span_ms).abs() < 1e-6);
    // The same scale: a plain move. Nonsense: the target.
    let moved = whole.towards(Window { start_ms: 50.0, ..whole }, 0.5);
    assert!((moved.start_ms - 25.0).abs() < 1e-9);
    assert_eq!(Window { start_ms: 0.0, span_ms: 0.0 }.towards(part, 0.3), part);
}
