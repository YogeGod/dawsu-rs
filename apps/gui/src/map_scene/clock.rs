//! The clock of a zoom: where between two pictures it is. It can turn around halfway without a
//! jump, and it says when it is done, so nothing asks for frames after that.

use eframe::egui::emath::easing::cubic_in_out;

/// How long the way into a mapset takes, and the way back out, in seconds.
pub(crate) const IN_S: f64 = 0.5;
pub(crate) const OUT_S: f64 = 0.35;

/// From 0 (out) to 1 (in).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Clock {
    /// The even way done when it last started or turned, and when that was.
    from: f64,
    since: f64,
    inwards: bool,
}

impl Clock {
    /// Starts at the outer end to go in, or at the inner end to go out.
    pub(crate) fn new(inwards: bool, now: f64) -> Self {
        Self { from: if inwards { 0.0 } else { 1.0 }, since: now, inwards }
    }

    fn way(&self, now: f64) -> f64 {
        let passed = (now - self.since).max(0.0);
        let (way, end) = if self.inwards { (self.from + passed / IN_S, 1.0) } else { (self.from - passed / OUT_S, 0.0) };
        // Rounding may leave it a hair before its end.
        if (way - end).abs() < 1e-9 { end } else { way.clamp(0.0, 1.0) }
    }

    /// Where the picture is, slow at both ends.
    pub(crate) fn at(&self, now: f64) -> f32 {
        cubic_in_out(self.way(now) as f32)
    }

    /// Goes the other way from where it is now.
    pub(crate) fn turn(&mut self, inwards: bool, now: f64) {
        if self.inwards != inwards {
            *self = Self { from: self.way(now), since: now, inwards };
        }
    }

    pub(crate) fn is_done(&self, now: f64) -> bool {
        self.way(now) == if self.inwards { 1.0 } else { 0.0 }
    }
}

#[cfg(test)]
#[path = "../../../../tests/apps/gui/unit/map_scene/clock.rs"]
mod tests;
