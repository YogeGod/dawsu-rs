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
#[path = "../../../tests/apps/gui/unit/song_cull.rs"]
mod tests;
