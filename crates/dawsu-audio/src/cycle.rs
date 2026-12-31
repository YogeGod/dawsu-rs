//! Cycle locators on the audio thread. With L < R playback loops: reaching R jumps back to L.
//! With R < L (a reversed pair) playback skips: reaching R jumps forward to L, then plays on.
//! Both cases jump to L, which the clock re-anchor in `StreamRender` relies on.

/// The cycle at `position_ms`: where to jump first (always L), then how many frames remain until
/// the next boundary, measured from the position after that jump. `None` means no boundary.
pub(crate) fn cycle_step(position_ms: f64, cycle: Option<(f64, f64)>, ms_per_frame: f64) -> (Option<f64>, Option<usize>) {
    let Some((left, right)) = cycle else {
        return (None, None);
    };
    if !left.is_finite() || !right.is_finite() || left == right || ms_per_frame.is_nan() || ms_per_frame <= 0.0 {
        return (None, None);
    }
    // A position within a hair of R counts as R, so float drift never renders a 1-frame block.
    let at_right = position_ms >= right - ms_per_frame * 1e-4;
    let frames_to_right = |from: f64| Some(((right - from) / ms_per_frame).ceil().max(1.0) as usize);
    if left < right {
        if at_right { (Some(left), frames_to_right(left)) } else { (None, frames_to_right(position_ms)) }
    } else if position_ms >= left {
        (None, None)
    } else if at_right {
        (Some(left), None)
    } else {
        (None, frames_to_right(position_ms))
    }
}

impl super::Mixer {
    /// Applies the cycle at the current position (jumping to L when due) and returns
    /// `sub_frames` capped at the next cycle boundary, so the block ends exactly on it.
    pub(crate) fn apply_cycle(&mut self, sub_frames: usize, ms_per_frame: f64) -> usize {
        if !self.playing {
            return sub_frames;
        }
        let (jump, boundary) = cycle_step(self.position_ms, self.cycle, ms_per_frame);
        if let Some(left) = jump {
            self.observer.wrap();
            self.seek_internal(left, false);
            self.cycle_wraps = self.cycle_wraps.wrapping_add(1);
        }
        boundary.map_or(sub_frames, |frames| sub_frames.min(frames))
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-audio/unit/cycle.rs"]
mod tests;
