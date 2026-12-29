const PAD: f64 = 0.065;

#[derive(Clone, Copy, Debug)]
pub(super) struct Row {
    pub start: f64,
    pub end: f64,
}

impl Row {
    pub fn time(self, fraction: f64) -> f64 {
        self.start + (fraction - PAD) * (self.end - self.start) / (1. - 2. * PAD)
    }

    pub fn fraction(self, time: f64) -> f64 {
        PAD + (time - self.start) * (1. - 2. * PAD) / (self.end - self.start)
    }
}

#[derive(Default)]
pub(super) struct Grid {
    boundaries: Vec<f64>,
    pub scale: usize,
    phase: f64,
    duration: f64,
}

impl Grid {
    pub fn new(starts: impl IntoIterator<Item = f64>, duration: f64) -> Self {
        let mut boundaries: Vec<_> = starts.into_iter().collect();
        let first = boundaries.partition_point(|&ms| ms <= 0.).saturating_sub(1);
        boundaries.drain(..first);
        if boundaries.is_empty() {
            boundaries.push(0.);
        }
        let first = boundaries[0];
        if first > 0. {
            let count = (first / 2000.).ceil() as usize;
            boundaries.splice(0..0, (0..count).map(|i| first - (count - i) as f64 * 2000.));
        }
        while boundaries.len() < 2 || boundaries[boundaries.len() - 1] < duration {
            boundaries.push(boundaries[boundaries.len() - 1] + 2000.);
        }
        Self { boundaries, duration, scale: 1, phase: 0. }
    }

    // One unit is one bar. Split the real interval at each join, including short bars.
    fn at(&self, unit: f64) -> f64 {
        let i = (unit.floor() as usize).min(self.boundaries.len() - 2);
        self.boundaries[i] + (unit - i as f64) * (self.boundaries[i + 1] - self.boundaries[i])
    }

    fn unit(&self, ms: f64) -> f64 {
        let i = self.boundaries.partition_point(|&t| t <= ms).saturating_sub(1).min(self.boundaries.len() - 2);
        i as f64 + (ms - self.boundaries[i]) / (self.boundaries[i + 1] - self.boundaries[i])
    }

    pub fn len(&self) -> usize {
        ((self.unit(self.duration) * self.scale as f64 + self.phase).ceil() as usize).max(1)
    }

    pub fn index(&self, ms: f64) -> usize {
        ((self.unit(ms) * self.scale as f64 + self.phase).floor() as usize).min(self.len() - 1)
    }

    pub fn row(&self, i: usize) -> Row {
        let unit = i as f64 - self.phase;
        Row { start: self.at(unit / self.scale as f64), end: self.at((unit + 1.) / self.scale as f64) }
    }

    pub fn zoom(&mut self, scale: usize, anchor: f64, fraction: f64) {
        self.scale = scale;
        self.phase = 0.;
        if scale == 1 {
            return;
        }
        // A row can span two tempi. Solve in sound time so the sample under the cursor stays put.
        let unit = self.unit(anchor) * scale as f64;
        let (mut lo, mut hi) = (unit - 1., unit);
        for _ in 0..40 {
            let mid = (lo + hi) / 2.;
            let row = Row { start: self.at(mid / scale as f64), end: self.at((mid + 1.) / scale as f64) };
            if row.time(fraction.clamp(PAD, 1. - PAD)) < anchor {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        self.phase = (-lo).rem_euclid(1.);
        self.phase -= (self.unit(0.) * scale as f64 + self.phase).floor();
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_bar_before_tempo_join_and_padded_edges_round_trip() {
        let grid = Grid::new([-300., 200., 2200., 2650., 3850.], 3800.);
        let row = grid.row(2);
        assert_eq!((row.start, row.end), (2200., 2650.));
        for time in [2175., 2200., 2356.78, 2650., 2675.] {
            assert!((row.time(row.fraction(time)) - time).abs() < 1e-8);
        }
        assert_eq!(grid.index(2650.), 3);
        assert_eq!(grid.index(0.), 0);
    }

    #[test]
    fn zoom_preserves_pointer_and_never_skips_an_intro_or_tail() {
        let mut grid = Grid::new([9000., 11000., 13000.], 13500.);
        let anchor = grid.row(grid.index(9000.)).time(0.73);
        grid.zoom(4, anchor, 0.73);
        assert!((grid.row(grid.index(anchor)).time(0.73) - anchor).abs() < 1e-7);
        assert!(grid.row(0).start <= 0.);
        assert!(grid.row(grid.len() - 1).end >= 13500.);
    }

    #[test]
    fn deep_zoom_skips_rows_before_song_start() {
        let mut grid = Grid::new([-1500., 500., 2500.], 2300.);
        grid.zoom(16, 200., 0.5);
        assert_eq!(grid.index(0.), 0);
        assert!(grid.row(0).end > 0.);
    }

    #[test]
    fn missing_grid_is_linear_and_seekable() {
        let grid = Grid::new([], 5100.);
        assert_eq!(grid.len(), 3);
        assert_eq!(grid.row(2).start, 4000.);
        assert_eq!(grid.index(5099.), 2);
    }
}
