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

    #[cfg(test)]
    pub(crate) fn is_inwards(&self) -> bool {
        self.inwards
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
mod tests {
    use super::*;

    #[test]
    fn it_ends_in_time_and_stays_there() {
        let clock = Clock::new(true, 10.0);
        assert_eq!((clock.at(10.0), clock.is_done(10.0)), (0.0, false));
        assert!((clock.at(10.25) - 0.5).abs() < 1e-3, "halfway in the middle");
        assert_eq!((clock.at(10.0 + IN_S), clock.is_done(10.0 + IN_S)), (1.0, true));
        assert_eq!((clock.at(99.0), clock.is_done(99.0)), (1.0, true));
        let out = Clock::new(false, 10.0);
        assert_eq!((out.at(10.0), out.at(10.0 + OUT_S), out.is_done(10.0 + OUT_S)), (1.0, 0.0, true));
        assert_eq!(out.at(9.0), 1.0, "a clock that runs back");
    }

    #[test]
    fn it_turns_around_without_a_jump() {
        for moment in [0.05, 0.2, 0.31, 0.49] {
            let mut clock = Clock::new(true, 0.0);
            let before = clock.at(moment);
            clock.turn(false, moment);
            assert!((clock.at(moment) - before).abs() < 1e-5, "{moment}");
            let mut last = before;
            for frame in 1..=30 {
                let q = clock.at(moment + f64::from(frame) / 60.0);
                assert!(q <= last, "it only goes back from there");
                last = q;
            }
            assert!(clock.is_done(moment + OUT_S) && last == 0.0);
            // And back in again.
            clock.turn(true, moment + 0.1);
            assert!(clock.is_inwards() && !clock.is_done(moment + 0.1) && clock.is_done(moment + 0.1 + IN_S));
        }
    }

    #[test]
    fn turning_to_where_it_goes_changes_nothing() {
        let mut clock = Clock::new(true, 0.0);
        clock.turn(true, 0.3);
        assert_eq!(clock, Clock::new(true, 0.0));
    }
}
