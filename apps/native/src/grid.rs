//! The timing grid as Tauri draws it (`drawTimingGrid`, `sectionBars` and `musicalBarStride` in
//! `ui/src/editor/canvas.js`; `snapColours`, `snapTickHeights` and `reducedDivisor` in
//! `helpers.js`): the marks one pass makes over a band, for the ruler or for the rows under it.

use dawsu_application::Document;
use eframe::egui::Color32;

/// What the grid is drawn from: the tempo sections (start, beat length, beats per bar), the
/// editor's own time-signature bars (start, beat length, beats per bar, first bar number), and the
/// snap (on with Grid or Relative, the long-snap beats and the divisor) and Snap mode Objects (the
/// lanes then show lines only at the hit objects, no grid).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spec {
    pub sections: Vec<(f64, f64, u32)>,
    pub editor_bars: Vec<(f64, f64, u32, i64)>,
    pub snap_grid: bool,
    pub objects_only: bool,
    pub beats: u32,
    pub divisor: u32,
}

impl Spec {
    pub fn of(document: &Document) -> Self {
        let c = &document.composer;
        Spec {
            sections: c.tempo.sections().iter().map(|s| (s.start.ms(), s.beat_length_ms, s.beats_per_bar)).collect(),
            editor_bars: document.editor_bars().iter().map(|b| (b.start, b.beat, b.numerator, b.bar)).collect(),
            snap_grid: c.snap_enabled && c.snap_mode != dawsu_editor::tempo::SnapMode::Objects,
            objects_only: objects_mode(document),
            beats: c.spacing.beats(),
            divisor: c.spacing.divisions(),
        }
    }
}

/// Snap mode Objects: placing, moving and resizing snap only to hit objects.
pub fn objects_mode(document: &Document) -> bool {
    document.composer.snap_mode == dawsu_editor::tempo::SnapMode::Objects
}

/// Whether the lanes show a line at each hit object: View › Object lines, or always in Snap mode
/// Objects, where they are the only lines.
pub fn object_lines_on(app: &dawsu_application::Application) -> bool {
    app.preferences().object_lines || object_lines_forced(app)
}

/// Whether Snap mode Objects forces the object lines on: every Object lines switch then shows
/// on and grayed out, with [`OBJECT_LINES_FORCED_TIP`].
pub fn object_lines_forced(app: &dawsu_application::Application) -> bool {
    app.document().is_some_and(objects_mode)
}

/// The hover text of a grayed-out Object lines switch in Snap mode Objects.
pub const OBJECT_LINES_FORCED_TIP: &str = "Always on in Snap mode Objects";

/// The hover text of a grayed-out grid snap control (Beat, Divisor, Triplets, the snap divisor) in
/// Snap mode Objects.
pub const GRID_SNAP_OFF_TIP: &str = "Snap mode Objects: switch to Grid to use";

/// The colour of the lines at hit objects: the palette's calm teal, see-through (alpha `0x65`).
pub fn object_line_colour(p: &crate::theme::Palette) -> Color32 {
    let [r, g, b, _] = p.teal.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, 0x65)
}

/// Merges overlapping `[px - half_width, px + half_width]` highlight bands so dense problem
/// markers when zoomed out never compound alpha into an opaque orange wall.
pub fn merged_problem_bands(mut xs: Vec<f32>, half_width: f32) -> Vec<(f32, f32)> {
    xs.retain(|x| x.is_finite());
    xs.sort_by(f32::total_cmp);
    let mut out: Vec<(f32, f32)> = Vec::with_capacity(xs.len());
    for x in xs {
        let (lo, hi) = (x - half_width, x + half_width);
        if let Some(last) = out.last_mut()
            && lo <= last.1
        {
            last.1 = last.1.max(hi);
        } else {
            out.push((lo, hi));
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A snap step between beats, by its reduced divisor (2 for a half beat, 4 for a quarter...).
    Sub(u32),
    Beat,
    /// A beat that starts a long snap (`beats` > 1).
    LongSnap,
    Bar,
    /// A bar of the editor's own time signatures.
    EditorBar,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    /// Pixels from the band's start time.
    pub x: f32,
    pub kind: Kind,
    /// The bar number the ruler writes beside it.
    pub label: Option<i64>,
}

/// `musicalBarStride`: bars doubled (1, 2, 4, 8...) until they span `min_px`.
fn musical_bar_stride(width_of_bar: f64, min_px: f64) -> i64 {
    // NaN and 0 both mean one bar, as JS `!(widthOfBar > 0)`.
    if width_of_bar.is_nan() || width_of_bar <= 0.0 {
        return 1;
    }
    let mut bars = 1;
    while (bars as f64) * width_of_bar < min_px && bars <= i64::MAX / 2 {
        bars *= 2;
    }
    bars
}

/// `reducedDivisor`: the smallest divisor a step falls on (tick 2 of 4 is a half).
pub fn reduced_divisor(tick: i64, divisor: u32) -> u32 {
    let divisor = i64::from(divisor.max(1));
    let (mut factor, mut remainder) = (divisor, (tick % divisor).abs());
    while remainder != 0 {
        (factor, remainder) = (remainder, factor % remainder);
    }
    (divisor / factor) as u32
}

/// `snapColours` (osu!lazer's divisor colours), red for any other divisor as `snapColour`.
pub fn snap_colour(reduced: u32) -> Color32 {
    crate::colour::colour32(crate::snap::divisor_colour(reduced), 255)
}

/// `snapTickHeights`: a snap step's tick height in the ruler.
pub fn snap_tick_height(reduced: u32) -> f32 {
    match reduced {
        2 => 9.0,
        3 | 4 => 7.0,
        6 | 8 => 5.0,
        _ => 4.0,
    }
}

/// `sectionBars`: the bar number each tempo section starts on.
fn section_bars(sections: &[(f64, f64, u32)]) -> Vec<i64> {
    let mut bars = Vec::with_capacity(sections.len());
    let mut bar = 1i64;
    for (i, &(origin, beat, meter)) in sections.iter().enumerate() {
        bars.push(bar);
        if let Some(&(next, _, _)) = sections.get(i + 1)
            && beat > 0.0
            && meter > 0
        {
            bar = bar.saturating_add((((next - origin) / (beat * f64::from(meter))) - 1e-9).ceil().max(0.0) as i64);
        }
    }
    bars
}

/// The marks of one `drawTimingGrid` pass from `start` to `end` at `zoom` px/ms; `ruler` thins the
/// editor's bars as the ruler does (60 px, not 28) and gives bar numbers.
pub fn marks(spec: &Spec, start: f64, end: f64, zoom: f64, ruler: bool) -> Vec<Mark> {
    let mut out = Vec::new();
    if !zoom.is_finite() || zoom <= 0.0 || !start.is_finite() || !end.is_finite() {
        return out;
    }
    let first_bars = section_bars(&spec.sections);
    let x_of = |t: f64| ((t - start) * zoom) as f32;
    for (i, &(origin, beat, meter)) in spec.sections.iter().enumerate() {
        if beat <= 0.0 || meter == 0 {
            continue;
        }
        let begin = start.max(if i > 0 { origin } else { start });
        let next = spec.sections.get(i + 1).map(|s| s.0);
        let until = end.min(next.unwrap_or(end));
        if begin >= until {
            continue;
        }
        let meter_i = i64::from(meter);
        let width_of_bar = beat * f64::from(meter) * zoom;
        let stride = if width_of_bar < 24.0 {
            meter_i.saturating_mul(musical_bar_stride(width_of_bar, 28.0))
        } else if beat * zoom < 12.0 {
            meter_i
        } else {
            1
        };
        if spec.snap_grid && spec.beats == 1 && spec.divisor > 1 {
            let eff_divisor = adaptive_divisor(spec.divisor, beat * zoom);
            if eff_divisor > 1 {
                let step = beat / f64::from(eff_divisor);
                let mut tick = ((begin - origin) / step).ceil() as i64;
                while tick < i64::MAX && origin + tick as f64 * step < until {
                    if tick % i64::from(eff_divisor) != 0 {
                        out.push(Mark { x: x_of(origin + tick as f64 * step), kind: Kind::Sub(reduced_divisor(tick, eff_divisor)), label: None });
                    }
                    tick += 1;
                }
            }
        }
        let step = beat * stride as f64;
        // Even the largest representable stride may still be subpixel.
        if !step.is_finite() || step * zoom < 1.0 {
            continue;
        }
        let every = musical_bar_stride(width_of_bar, 60.0);
        let mut n = ((begin - origin) / step).ceil() as i64;
        while n < i64::MAX && origin + n as f64 * step < until {
            let Some(tick) = n.checked_mul(stride) else { break };
            let x = x_of(origin + n as f64 * step);
            let bar = spec.editor_bars.is_empty() && tick % meter_i == 0;
            let long_snap = spec.snap_grid && spec.beats > 1 && tick % i64::from(spec.beats) == 0;
            let bar_index = tick.div_euclid(meter_i);
            let number = first_bars[i].saturating_add(bar_index);
            let room = next.map_or(f64::INFINITY, |next| (next - start) * zoom - f64::from(x));
            let label = (ruler && bar && bar_index.rem_euclid(every) == 0 && room >= (number.to_string().len() * 8 + 8) as f64).then_some(number);
            let kind = if bar {
                Kind::Bar
            } else if long_snap {
                Kind::LongSnap
            } else {
                Kind::Beat
            };
            out.push(Mark { x, kind, label });
            n += 1;
        }
    }
    for (i, &(section_start, beat, numerator, first)) in spec.editor_bars.iter().enumerate() {
        let begin = start.max(section_start);
        let until = end.min(spec.editor_bars.get(i + 1).map_or(end, |s| s.0));
        let length = beat * f64::from(numerator);
        let stride = musical_bar_stride(length * zoom, if ruler { 60.0 } else { 28.0 });
        let step = length * stride as f64;
        if begin >= until || !step.is_finite() || step * zoom < 1.0 {
            continue;
        }
        let mut n = ((begin - section_start) / step).ceil() as i64;
        while n < i64::MAX && section_start + n as f64 * step < until {
            out.push(Mark {
                x: x_of(section_start + n as f64 * step),
                kind: Kind::EditorBar,
                label: ruler.then_some(first.saturating_add(n.saturating_mul(stride))),
            });
            n += 1;
        }
    }
    out
}

/// The editor's lane grid marks (`marks` with `ruler: false`): none in Snap mode Objects, where the
/// lanes show lines only at the hit objects. The ruler and the Overview rows keep the grid.
pub fn lane_marks(spec: &Spec, start: f64, end: f64, zoom: f64) -> Vec<Mark> {
    if spec.objects_only { Vec::new() } else { marks(spec, start, end, zoom, false) }
}

/// Steps an even divisor down (16 -> 8 -> 4 -> 2, 12 -> 6 -> 3) until adjacent subdivision lines
/// have at least 6 px of room instead of vanishing all at once when zooming out.
fn adaptive_divisor(divisor: u32, beat_px: f64) -> u32 {
    let mut d = divisor;
    while d > 1 && beat_px / f64::from(d) < 6.0 {
        if d.is_multiple_of(2) {
            d /= 2;
        } else {
            return 1;
        }
    }
    d
}

/// Only reduce the editor's visual emphasis, keeping bar lines clearly stronger than beats and
/// subdivisions. The ruler, Overview and snap marks keep the original palette and timing.
pub(crate) fn editor_palette(p: &crate::theme::Palette) -> crate::theme::Palette {
    crate::theme::Palette {
        grid_sub: p.grid_sub.gamma_multiply(0.50),
        grid_beat: p.grid_beat.gamma_multiply(0.72),
        grid_bar: p.grid_bar.gamma_multiply(0.95),
        ..*p
    }
}

/// The grid lines of `marks` (from `marks(.., ruler: false)`) down `band`, in the colour scheme's
/// grid tokens: the editor's lane grid, shared with the Overview rows (R-OVX-SHARED-RULER).
pub(crate) fn paint_lines(painter: &eframe::egui::Painter, band: eframe::egui::Rect, marks: &[Mark], time_left: f32, p: &crate::theme::Palette) {
    let band_painter = painter.with_clip_rect(band);
    for mark in marks {
        let grid_col = match mark.kind {
            Kind::Sub(_) => p.grid_sub,
            Kind::Beat => p.grid_beat,
            _ => p.grid_bar,
        };
        let x = time_left + mark.x.round() + 0.5;
        band_painter.vline(x, band.top()..=band.bottom(), eframe::egui::Stroke::new(1.0, grid_col));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn design_c_grid_keeps_beat_hierarchy_and_dense_snap_positions() {
        let p = crate::theme::DARK;
        let quiet = editor_palette(&p);
        assert!(0 < quiet.grid_sub.a() && quiet.grid_sub.a() < quiet.grid_beat.a() && quiet.grid_beat.a() < quiet.grid_bar.a());
        assert!(quiet.grid_sub.a() < p.grid_sub.a() && quiet.grid_beat.a() < p.grid_beat.a() && quiet.grid_bar.a() < p.grid_bar.a());
        assert_eq!(quiet.song_grid_bar, p.song_grid_bar);
        let grid = spec(vec![(0., 500., 4)]);
        let dense = lane_marks(&grid, 0., 8000., 0.04);
        let bars: Vec<_> = dense.iter().filter(|m| m.kind == Kind::Bar).map(|m| m.x).collect();
        assert_eq!(bars, [0., 80., 160., 240.]); // the right edge belongs to the next viewport
    }

    fn spec(sections: Vec<(f64, f64, u32)>) -> Spec {
        Spec { sections, ..Spec::default() }
    }

    /// 120 BPM 4/4 from 0 at 0.2 px/ms: a beat is 100 px, so every beat is drawn and every bar
    /// numbered; bar 2 starts at 2000 ms, 400 px in.
    #[test]
    fn beats_and_numbered_bars() {
        let m = marks(&spec(vec![(0.0, 500.0, 4)]), 0.0, 2100.0, 0.2, true);
        let kinds: Vec<_> = m.iter().map(|m| (m.x, m.kind, m.label)).collect();
        assert_eq!(
            kinds,
            vec![(0.0, Kind::Bar, Some(1)), (100.0, Kind::Beat, None), (200.0, Kind::Beat, None), (300.0, Kind::Beat, None), (400.0, Kind::Bar, Some(2)),]
        );
    }

    /// Zoomed far out (a bar under 24 px) only bars are drawn, doubled until they span 28 px;
    /// numbers go on bars doubled until 60 px.
    #[test]
    fn far_out_thins_bars_musically() {
        // A bar is 2000 ms; at 0.005 px/ms it is 10 px: stride 4 bars (40 px), numbers every 8 bars.
        let m = marks(&spec(vec![(0.0, 500.0, 4)]), 0.0, 64_000.0, 0.005, true);
        assert!(m.iter().all(|m| m.kind == Kind::Bar));
        assert_eq!(m.iter().map(|m| m.x).collect::<Vec<_>>(), vec![0.0, 40.0, 80.0, 120.0, 160.0, 200.0, 240.0, 280.0]);
        assert_eq!(m.iter().filter_map(|m| m.label).collect::<Vec<_>>(), vec![1, 9, 17, 25]);
    }

    /// Snap on Grid at 1/4: three coloured quarter steps between beats, the half step taller.
    #[test]
    fn snap_steps_between_beats() {
        let s = Spec { snap_grid: true, beats: 1, divisor: 4, ..spec(vec![(0.0, 500.0, 4)]) };
        let subs: Vec<_> = marks(&s, 0.0, 499.0, 0.2, true)
            .into_iter()
            .filter_map(|m| match m.kind {
                Kind::Sub(d) => Some((m.x, d)),
                _ => None,
            })
            .collect();
        assert_eq!(subs, vec![(25.0, 4), (50.0, 2), (75.0, 4)]);
        assert_eq!((snap_tick_height(2), snap_tick_height(4), snap_colour(2)), (9.0, 7.0, Color32::from_rgb(0xed, 0x11, 0x21)));
    }

    /// A 3-minute 180 BPM song over 1000 px (the Overview at 1x): the ruler and the lane grid both
    /// draw marks, left to right, inside the window, at least 24 px apart; numbered bars at least
    /// 60 px apart.
    #[test]
    fn whole_song_over_1000_px_keeps_sane_spacing() {
        let s = spec(vec![(0.0, 60_000.0 / 180.0, 4)]);
        let (end, width) = (180_000.0, 1000.0);
        for ruler in [true, false] {
            let m = marks(&s, 0.0, end, width / end, ruler);
            assert!(m.len() >= 10, "ruler {ruler}: {} marks", m.len());
            assert!(m.iter().all(|m| (0.0..=width as f32 + 0.5).contains(&m.x)), "ruler {ruler}: inside the window");
            for pair in m.windows(2) {
                assert!(pair[1].x - pair[0].x >= 24.0, "ruler {ruler}: {:?} then {:?}", pair[0], pair[1]);
            }
            let labels: Vec<f32> = m.iter().filter(|m| m.label.is_some()).map(|m| m.x).collect();
            assert!(!ruler || labels.len() >= 2, "the ruler numbers bars");
            assert!(labels.windows(2).all(|w| w[1] - w[0] >= 60.0), "ruler {ruler}: labels {labels:?}");
        }
    }

    /// A second tempo section starts its own bar count; a bar too close to it is not numbered.
    #[test]
    fn sections_number_on_and_leave_room() {
        // Bar 1 at 0, bar 2 at 2000; the section at 2050 starts bar 3. Bar 2 has 10 px of room.
        let m = marks(&spec(vec![(0.0, 500.0, 4), (2050.0, 500.0, 4)]), 0.0, 4200.0, 0.2, true);
        let labels: Vec<_> = m.iter().filter_map(|m| m.label.map(|l| (m.x, l))).collect();
        assert_eq!(labels, vec![(0.0, 1), (410.0, 3), (810.0, 4)]);
        assert_eq!(reduced_divisor(6, 8), 4);
        assert_eq!(reduced_divisor(-3, 4), 4);
    }

    #[test]
    fn extreme_timing_points_keep_grid_work_proportional_to_pixels() {
        for beat in [0.0001, 1e-13, 1e-25, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut s = spec(vec![(0., beat, 4), (90000., 500., 4)]);
            s.editor_bars.push((0., beat, 4, 1));
            let m = marks(&s, 0., 180000., 1000. / 180000., true);
            assert!(m.len() <= 80, "{} marks", m.len());
            assert!(m.iter().all(|mark| mark.x.is_finite()));
            assert!(m.iter().any(|mark| mark.x >= 500.));
        }
    }

    #[test]
    fn t12_extreme_map_uses_bounded_editor_beats_and_preserves_source() {
        let scratch = dawsu_test_support::Scratch::new("extreme-grid");
        let path = scratch.path("extreme.osu");
        for (raw, expected) in [("1e-13", 6.), ("100000", 60_000.), ("500", 500.)] {
            let source = format!("osu file format v14\n[General]\nMode: 0\n[TimingPoints]\n0,{raw},4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n");
            std::fs::write(&path, &source).unwrap();
            let doc = Document::read(&path).unwrap();
            assert_eq!(doc.file.to_bytes(), source.as_bytes());
            let spec = Spec::of(&doc);
            assert_eq!(spec.sections[0].1, expected);
            let now = std::time::Instant::now();
            let result = marks(&spec, 0., 180000., 1000. / 180000., true);
            eprintln!("{raw}: {} marks in {:?}", result.len(), now.elapsed());
            assert!(!result.is_empty() && result.len() <= 80);
            assert!(result.iter().all(|m| m.x.is_finite()));
        }
    }

    #[test]
    fn merged_problem_bands_collapses_overlapping_ranges_and_ignores_non_finite() {
        let bands = merged_problem_bands(vec![100.0, f32::NAN, 104.0, 108.0, 200.0, f32::INFINITY], 4.5);
        assert_eq!(bands, vec![(95.5, 112.5), (195.5, 204.5)]);
        assert!(merged_problem_bands(vec![], 4.5).is_empty());
    }
}
