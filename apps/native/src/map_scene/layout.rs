//! Where everything of a mapset's picture sits, from one number `q`: 0 is the open song inside the
//! song list, 1 is the Mapset Overview, and every value between is a frame of the zoom from one to
//! the other. Pure: the same input gives the same rectangles, and nothing here draws or reads the
//! app. Nothing is ever scaled as a picture (egui blurs scaled text): each frame is laid out anew.

use eframe::egui::{Rect, pos2};

/// The bar with "Songs › Title", the legend and the zoom.
pub(crate) const BAR_H: f32 = 43.0;
/// The background picture with the title and the actions.
pub(crate) const PICTURE_H: f32 = 172.0;
/// The same on a low window.
pub(crate) const PICTURE_LOW_H: f32 = 118.0;
/// The Overview of a window lower than this takes the low picture.
const LOW: f32 = 700.0;
/// The whole-song strip, shown while zoomed in. It covers the foot of the picture, so nothing
/// below it moves when it comes and goes (a second click of a double-click still lands).
pub(crate) const STRIP_H: f32 = 22.0;
/// The Song waveform row in the list and on the Overview.
const SONG_H: [f32; 2] = [40.0, 50.0];
/// The ruler in the list and on the Overview (the editor's own ruler there).
const RULER_H: [f32; 2] = [26.0, crate::timeline::RULER_H];
/// The line with the selected difficulty's numbers under the Overview's rows.
pub(crate) const INFO_H: f32 = 28.0;
/// The heading over the first song of the list.
pub(crate) const HEADING_ABOVE_LIST: f32 = 28.0;
/// A difficulty row inside the list.
pub(crate) const LIST_ROW_H: f32 = 24.0;
/// A folded difficulty row on the Overview: it fills the window between these heights.
pub(crate) const ROW_MIN: f32 = 34.0;
pub(crate) const ROW_MAX: f32 = 66.0;
/// The unfolded row: at least this, and `LANE_H` for each lane it shows.
pub(crate) const OPEN_MIN: f32 = 148.0;
const LANE_H: f32 = 18.0;
/// The volume curve under the unfolded row.
pub(crate) const VOLUME_H: f32 = 84.0;
/// Free space kept under the last row.
const BOTTOM: f32 = 10.0;
/// The names beside the lanes, on the Overview.
const NAMES_MIN: f32 = 340.0;
const NAMES_MAX: f32 = 460.0;

/// The visible part of the song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Window {
    pub(crate) start_ms: f64,
    pub(crate) span_ms: f64,
}

impl Window {
    /// The window `t` (0 to 1) on the way from `self` to `to`. The scale changes by ratio, so the
    /// zoom looks even, and the start follows the scale, so the time both windows agree on stays
    /// at its place on the screen instead of drifting sideways.
    pub(crate) fn towards(self, to: Window, t: f32) -> Window {
        let t = f64::from(t.clamp(0.0, 1.0));
        let usable = |w: &Window| w.span_ms > 0.0 && w.span_ms.is_finite() && w.start_ms.is_finite();
        if !usable(&self) || !usable(&to) {
            return to;
        }
        let span_ms = self.span_ms * (to.span_ms / self.span_ms).powf(t);
        let whole = self.span_ms - to.span_ms;
        let done = if whole.abs() < 1e-6 * self.span_ms { t } else { (self.span_ms - span_ms) / whole };
        Window { start_ms: self.start_ms + (to.start_ms - self.start_ms) * done, span_ms }
    }
}

/// One difficulty of the picture, in screen order.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct RowIn {
    pub(crate) lanes: usize,
    /// How far the row is unfolded, 0 to 1.
    pub(crate) open: f32,
    /// How far its volume curve is unfolded, 0 to 1 (it needs the row unfolded too).
    pub(crate) volume: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Inputs<'a> {
    /// The open song's place in the list (`q` 0).
    pub(crate) list: Rect,
    /// The Overview's place (`q` 1).
    pub(crate) overview: Rect,
    /// The width of the names beside the lanes, in the list and on the Overview.
    pub(crate) names_w: [f32; 2],
    /// The height of the picture part in the list.
    pub(crate) list_picture_h: f32,
    pub(crate) rows: &'a [RowIn],
    /// A row height the user set (Ctrl+Shift+wheel) in place of the fitted one.
    pub(crate) row_height: Option<f32>,
    /// The height of the song sections, 0 without any.
    pub(crate) sections_h: f32,
    /// How far the whole-song strip is out, 0 to 1.
    pub(crate) strip: f32,
    /// The width the differences take at the right.
    pub(crate) side_w: f32,
    /// In the list: the height of the empty Hitsounds row of a mapset without hitsounds.
    pub(crate) slot_h: f32,
}

/// One row, measured from the top of all rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RowOut {
    pub(crate) y: f32,
    /// The whole height, the volume curve included.
    pub(crate) h: f32,
    /// The part of it at the bottom for the volume curve.
    pub(crate) volume_h: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Layout {
    pub(crate) area: Rect,
    pub(crate) names_w: f32,
    pub(crate) bar: Rect,
    pub(crate) picture: Rect,
    pub(crate) strip: Rect,
    /// The ruler with the song sections under it.
    pub(crate) ruler: Rect,
    pub(crate) song: Rect,
    /// The empty Hitsounds row, in the list only.
    pub(crate) slot: Rect,
    /// Where the rows show; they scroll inside it.
    pub(crate) rows_view: Rect,
    /// The differences, beside the ruler and the rows.
    pub(crate) side: Rect,
    /// The selected difficulty's numbers.
    pub(crate) info: Rect,
    pub(crate) rows: Vec<RowOut>,
    pub(crate) rows_h: f32,
}

impl Layout {
    /// The time area's left edge.
    pub(crate) fn time_left(&self) -> f32 {
        self.area.left() + self.names_w
    }

    /// How far the rows can scroll.
    #[cfg(test)]
    pub(crate) fn overflow(&self) -> f32 {
        (self.rows_h - self.rows_view.height()).max(0.0)
    }

    /// Row `i` on the screen with the rows scrolled down by `scroll`.
    pub(crate) fn row(&self, i: usize, scroll: f32) -> Rect {
        let row = self.rows[i];
        let top = self.rows_view.top() + row.y - scroll;
        Rect::from_min_max(pos2(self.rows_view.left(), top), pos2(self.rows_view.right(), top + row.h))
    }
}

/// The names column of the Overview for a window of this width: whole points, so the lanes beside
/// it start on a pixel as the editor's do.
pub(crate) fn names_width(width: f32) -> f32 {
    (width * 0.29).round().clamp(NAMES_MIN, NAMES_MAX)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::from_min_max(a.min.lerp(b.min, t), a.max.lerp(b.max, t))
}

/// The height of an unfolded row without its volume curve.
pub(crate) fn open_height(lanes: usize) -> f32 {
    (6.0 + LANE_H * lanes as f32).max(OPEN_MIN)
}

/// Every row's height on the Overview, given the free height for all of them.
fn overview_heights(rows: &[RowIn], free: f32, row_height: Option<f32>) -> Vec<f32> {
    let unfolded: f32 = rows.iter().map(|r| r.open * (open_height(r.lanes) + VOLUME_H * r.volume)).sum();
    let folded: f32 = rows.iter().map(|r| 1.0 - r.open).sum();
    let base = row_height.unwrap_or_else(|| ((free - unfolded) / folded.max(0.5)).clamp(ROW_MIN, ROW_MAX));
    // A row the user made taller than the unfolded one stays as tall when it unfolds.
    rows.iter().map(|r| lerp(base, open_height(r.lanes).max(base), r.open) + VOLUME_H * r.volume * r.open).collect()
}

pub(crate) fn layout(q: f32, input: &Inputs<'_>) -> Layout {
    let t = q.clamp(0.0, 1.0);
    let area = lerp_rect(input.list, input.overview, t);
    let names_w = lerp(input.names_w[0], input.names_w[1], t);
    let right = area.right() - input.side_w * t;
    let band = |top: f32, right: f32, h: f32| Rect::from_min_max(pos2(area.left(), top), pos2(right, top + h));
    let picture_h = if input.overview.height() < LOW { PICTURE_LOW_H } else { PICTURE_H };
    let bar = band(area.top(), area.right(), lerp(0.0, BAR_H, t));
    let picture = band(bar.bottom(), area.right(), lerp(input.list_picture_h, picture_h, t));
    let strip_h = STRIP_H * input.strip * t;
    let strip = band(picture.bottom() - strip_h, area.right(), strip_h);
    let ruler = band(picture.bottom(), right, lerp(RULER_H[0], RULER_H[1] + input.sections_h, t));
    let song = band(ruler.bottom(), right, lerp(SONG_H[0], SONG_H[1], t));
    let slot = band(song.bottom(), right, lerp(input.slot_h, 0.0, t));
    let info = Rect::from_min_max(pos2(area.left(), area.bottom() - INFO_H * t), area.max);
    // The fitted height counts with the Overview's own sizes, so rows keep growing evenly.
    let around = BAR_H + picture_h + RULER_H[1] + input.sections_h + SONG_H[1] + INFO_H;
    let heights = overview_heights(input.rows, input.overview.height() - around - BOTTOM, input.row_height);
    let rows_view = Rect::from_min_max(pos2(area.left(), slot.bottom()), pos2(right, info.top().max(slot.bottom())));
    let side = Rect::from_min_max(pos2(right, picture.bottom()), pos2(area.right(), info.top().max(picture.bottom())));
    let mut y = 0.0;
    let rows: Vec<RowOut> = input
        .rows
        .iter()
        .zip(&heights)
        .map(|(row, height)| {
            let out = RowOut { y, h: lerp(LIST_ROW_H, *height, t), volume_h: VOLUME_H * row.volume * row.open * t };
            y += out.h;
            out
        })
        .collect();
    Layout { area, names_w, bar, picture, strip, ruler, song, slot, rows_view, side, info, rows, rows_h: y + BOTTOM * t }
}

#[cfg(test)]
mod tests {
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
    fn nothing_overlaps_at_any_size_or_moment() {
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
    }

    #[test]
    fn a_normal_mapset_fits_and_a_huge_one_scrolls() {
        let fits = at(1600.0, 900.0, &rows(6), 1.0);
        assert_eq!(fits.overflow(), 0.0);
        assert!(fits.row(5, 0.0).bottom() <= fits.rows_view.bottom());
        let huge = at(1600.0, 900.0, &rows(250), 1.0);
        assert!(huge.overflow() > 0.0);
        assert!((huge.rows[0].h - ROW_MIN).abs() < 0.01, "folded rows stop shrinking");
        assert!(huge.row(249, huge.overflow()).bottom() <= huge.rows_view.bottom(), "the last row can be reached");
    }

    #[test]
    fn the_ends_are_the_list_and_the_overview() {
        let r = rows(5);
        let (list, overview) = (at(1600.0, 900.0, &r, 0.0), at(1600.0, 900.0, &r, 1.0));
        assert_eq!((list.bar.height(), list.strip.height(), list.side.width(), list.info.height()), (0.0, 0.0, 0.0, 0.0));
        assert!(list.rows.iter().all(|row| (row.h - LIST_ROW_H).abs() < 0.01 && row.volume_h == 0.0));
        assert_eq!((overview.bar.height(), overview.picture.height(), overview.side.width()), (BAR_H, PICTURE_H, 300.0));
        assert_eq!(overview.rows[2].h, open_height(r[2].lanes) + VOLUME_H);
        assert_eq!(overview.rows[2].volume_h, VOLUME_H);
        assert_eq!(at(1600.0, 900.0, &r, 1.0), overview, "the same input gives the same picture");
    }

    #[test]
    fn a_zoom_moves_every_edge_one_way() {
        let r = rows(6);
        let mut last = at(1600.0, 900.0, &r, 0.0);
        for step in 1..=40 {
            let now = at(1600.0, 900.0, &r, step as f32 / 40.0);
            assert!(now.area.top() <= last.area.top() && now.area.bottom() >= last.area.bottom());
            assert!(last.rows.iter().zip(&now.rows).all(|(a, b)| b.h >= a.h - 0.01));
            last = now;
        }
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
}
