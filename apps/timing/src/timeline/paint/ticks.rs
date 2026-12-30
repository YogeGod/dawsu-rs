use super::*;
use crate::theme::tick_color;
use dawsu_timing_session::{SnapGrid, SnapTick};

pub(super) fn label(t: SnapTick) -> String {
    let position = if t.denominator == 1 { "Beat".to_owned() } else { format!("{}/{}", t.numerator, t.denominator) };
    format!("{position} · {:.2} ms", t.time_ms)
}

struct Tick {
    x: f32,
    height: f32,
    color: C,
}

pub(super) fn whole_height(downbeat: bool) -> f32 {
    if downbeat { 10. } else { 7. }
}

pub(super) fn mark_height(rank: f32, lane: f32) -> f32 {
    (rank + 2.) * (lane / 28.).sqrt()
}

pub(super) fn strip(lane: f32) -> f32 {
    mark_height(5., lane)
}

fn visible(grid: &SnapGrid<'_>, beats: &[Beat], row: Row, lane: Rect) -> Vec<Tick> {
    let mut ticks: Vec<Tick> = Vec::new();
    for t in grid.between(row.time(0.), row.time(1.)) {
        let x = x_at(lane, row, t.time_ms);
        let height = match t.denominator {
            1 => {
                // A red point can continue the previous bar. Follow the sheet's beat index.
                let i = beats.partition_point(|b| b.time_ms < t.time_ms - 1e-5);
                whole_height(beats.get(i).is_some_and(|b| (b.time_ms - t.time_ms).abs() <= 1e-5 && b.index == 0))
            }
            2 => 5.,
            3 | 4 => 4.,
            _ => 3.,
        };
        let tick = Tick { x, height, color: tick_color(t.denominator) };
        if let Some(last) = ticks.last_mut()
            && x - last.x < 3.
        {
            // Prefer a whole beat, including a new red just after the previous lattice.
            if height > last.height || (height == 7. && last.height == 7.) {
                *last = tick;
            }
        } else {
            ticks.push(tick);
        }
    }
    ticks
}

pub(super) fn draw(p: &Painter, grid: &SnapGrid<'_>, beats: &[Beat], row: Row, lane: Rect, ruler: Option<f32>) {
    let ticks = visible(grid, beats, row, lane);
    if ticks.is_empty() {
        return;
    }
    let base = lane.bottom() - 1.;
    p.hline(lane.x_range(), base, (1., C::from_white_alpha(36)));
    let mark = |t: &Tick, bottom: f32, height: f32| {
        let top = bottom - height;
        p.vline(t.x, top - 0.5..=bottom, (3.5, C::from_black_alpha(220)));
        p.vline(t.x, top..=bottom, (1.7, t.color));
    };
    for (i, t) in ticks.iter().enumerate() {
        let height = mark_height(t.height, lane.height());
        if t.height < 7. && (i == 0 || t.x - ticks[i - 1].x >= 14.) && ticks.get(i + 1).is_none_or(|next| next.x - t.x >= 14.) {
            p.vline(t.x, lane.top()..=base - height, (1., t.color.gamma_multiply(0.09)));
        }
        mark(t, base, height);
        if let Some(y) = ruler {
            mark(t, y, (t.height * 0.6).round());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_timing_session::Line;

    #[test]
    fn painted_ticks_grow_with_lane_height_without_changing_their_rank() {
        for lane in [28., 42., 56., 84.] {
            let h = |rank| mark_height(rank, lane);
            assert!(h(3.) >= 5. && h(5.) <= strip(lane));
            assert!(h(10.) > h(7.) && h(7.) > h(5.));
            assert!(h(10.) < lane * 0.5);
        }
        assert!(mark_height(3., 84.) > mark_height(3., 28.));
    }

    #[test]
    fn twelfths_follow_reduced_colors_and_keep_whole_beats_taller() {
        let lines = [Line::new(0., 500., 4)];
        let grid = SnapGrid::new(&lines, 500., 12);
        let lane = Rect::from_min_size(Pos2::ZERO, vec2(600., HEIGHT));
        let row = Row { start: 0., end: 500. };
        let beats = [Beat { time_ms: 0., beat_ms: 500., meter: 4, bar: 1, index: 0 }];
        let ticks = visible(&grid, &beats, row, lane);
        assert_eq!(ticks.len(), 13);
        for (tick, d) in ticks.iter().zip([1, 12, 6, 4, 3, 12, 2, 12, 3, 4, 6, 12, 1]) {
            assert_eq!(tick.color, tick_color(d));
        }
        assert!(ticks[0].height > ticks[12].height && ticks[12].height > ticks[6].height);
        assert!(ticks[6].height > ticks[1].height);
        assert_eq!(label(grid.nearest(333.).unwrap()), "2/3 · 333.33 ms");
    }

    #[test]
    fn dense_pickups_and_partial_bars_keep_the_reset_without_a_false_downbeat() {
        let mut lines = [Line::new(500., 500., 4), Line::new(1010., 400., 4)];
        lines[1].omit_first_bar = true;
        let grid = SnapGrid::new(&lines, 2000., 16);
        let row = Row { start: 0., end: 1800. };
        let lane = Rect::from_min_size(Pos2::ZERO, vec2(100., HEIGHT));
        let beats = [Beat { time_ms: 1010., beat_ms: 400., meter: 4, bar: 1, index: 1 }];
        let ticks = visible(&grid, &beats, row, lane);
        assert_eq!(ticks[0].x, x_at(lane, row, 0.));
        assert!(ticks.windows(2).all(|pair| pair[1].x - pair[0].x >= 3.));
        assert!(ticks.iter().all(|t| lane.x_range().contains(t.x)));
        assert!(ticks.iter().all(|t| t.height <= 7.));
        assert!(ticks.iter().any(|t| t.x == x_at(lane, row, 1010.) && t.height == 7.));
    }
}
