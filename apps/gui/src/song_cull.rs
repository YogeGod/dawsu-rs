//! Which song-row objects can be on screen (P2-05 S3, FIX-11): index ranges found with
//! `partition_point` instead of scanning every slider, spinner and circle each frame.

use std::ops::Range;

/// Spans (sliders, spinners) sorted by start that may overlap `[lo_ms, hi_ms]`: a span starts at
/// most `max_span_ms` before it ends, so any span starting before `lo_ms - max_span_ms` has ended.
/// The caller still checks each span's own overlap.
pub fn span_range(starts: impl Fn(usize) -> f64, len: usize, max_span_ms: f64, lo_ms: f64, hi_ms: f64) -> Range<usize> {
    let lo = partition(len, |i| starts(i) < lo_ms - max_span_ms);
    let hi = partition(len, |i| starts(i) <= hi_ms);
    lo..hi.max(lo)
}

/// Points (circles, slider heads) sorted by time inside `[lo_ms, hi_ms]`.
pub fn point_range(times: impl Fn(usize) -> f64, len: usize, lo_ms: f64, hi_ms: f64) -> Range<usize> {
    let lo = partition(len, |i| times(i) < lo_ms);
    let hi = partition(len, |i| times(i) <= hi_ms);
    lo..hi.max(lo)
}

/// `slice::partition_point` over indices `0..len`.
fn partition(len: usize, pred: impl Fn(usize) -> bool) -> usize {
    let (mut lo, mut hi) = (0, len);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if pred(mid) { lo = mid + 1 } else { hi = mid }
    }
    lo
}

#[cfg(test)]
mod tests {
    use super::{point_range, span_range};

    #[test]
    fn song_objects_culled_to_view() {
        // Sorted by start (as `timeline::song` sorts them): a long slider from 0 to 5000 crosses
        // the view 4000..6000 although it starts well left of it.
        let spans = [(0.0, 5000.0), (1000.0, 1200.0), (4500.0, 4600.0), (7000.0, 7500.0)];
        let max = spans.iter().map(|s| s.1 - s.0).fold(0.0, f64::max);
        let r = span_range(|i| spans[i].0, spans.len(), max, 4000.0, 6000.0);
        let shown: Vec<_> = spans[r].iter().filter(|s| s.1 >= 4000.0 && s.0 <= 6000.0).collect();
        assert_eq!(shown, vec![&(0.0, 5000.0), &(4500.0, 4600.0)], "the long slider stays, the far ones go");

        let points = [100.0, 3999.0, 4000.0, 5000.0, 6000.0, 6001.0];
        let r = point_range(|i| points[i], points.len(), 4000.0, 6000.0);
        assert_eq!(&points[r], &[4000.0, 5000.0, 6000.0]);
    }

    #[test]
    fn empty_and_out_of_view_give_empty_ranges() {
        assert!(point_range(|_| 0.0, 0, 0.0, 10.0).is_empty());
        let points = [1.0, 2.0];
        assert!(point_range(|i| points[i], 2, 100.0, 200.0).is_empty());
        assert!(span_range(|i| points[i], 2, 0.5, 100.0, 200.0).is_empty());
    }
}
