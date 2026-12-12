//! Cubase-style waveform data: true min/max and RMS per column, so a drawing shows where the
//! attack really starts (owner direction 2026-12-12; the old 40-bar outline made it look late).

/// Columns stored per row thumbnail.
pub const THUMB_COLUMNS: usize = 256;
/// Columns the preview strip keeps for the selected sample.
pub const PREVIEW_COLUMNS: usize = 2_048;

/// A waveform as `min`, `max` (both `-127..=127`, the sample value times 127) and `rms`
/// (`0..=255`, times 255) per column. All three have the same length.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WaveColumns {
    pub min: Vec<i8>,
    pub max: Vec<i8>,
    pub rms: Vec<u8>,
}

/// One drawn pixel column, values in `-1.0..=1.0` (`rms` in `0.0..=1.0`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WavePixel {
    pub min: f32,
    pub max: f32,
    pub rms: f32,
}

fn quantize_signed(v: f32) -> i8 {
    // Round away from zero, so a quiet click never vanishes into a 0 column.
    let v = if v.is_finite() { v.clamp(-1.0, 1.0) * 127.0 } else { 0.0 };
    let q = if v > 0.0 { v.ceil() } else { v.floor() };
    q as i8
}

impl WaveColumns {
    /// `n` columns over interleaved `samples` with `channels` channels. A column takes the lowest
    /// and highest value of any channel in its frames, and the RMS of all of them. With fewer
    /// frames than columns, a column repeats its nearest frame, so no column is a hole.
    /// NaN and infinite samples count as 0.
    pub fn from_samples(samples: &[f32], channels: usize, n: usize) -> Self {
        let channels = channels.max(1);
        let frames = samples.len() / channels;
        let mut out = Self { min: Vec::with_capacity(n), max: Vec::with_capacity(n), rms: Vec::with_capacity(n) };
        if frames == 0 || n == 0 {
            out.min.resize(n, 0);
            out.max.resize(n, 0);
            out.rms.resize(n, 0);
            return out;
        }
        for col in 0..n {
            let start = col * frames / n;
            let end = ((col + 1) * frames / n).max(start + 1).min(frames);
            let (mut lo, mut hi, mut sq, mut count) = (0.0_f32, 0.0_f32, 0.0_f64, 0_usize);
            let mut first = true;
            for v in &samples[start * channels..end * channels] {
                let v = if v.is_finite() { *v } else { 0.0 };
                if first {
                    (lo, hi, first) = (v, v, false);
                } else {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
                sq += f64::from(v) * f64::from(v);
                count += 1;
            }
            let rms = (sq / count.max(1) as f64).sqrt() as f32;
            out.min.push(quantize_signed(lo));
            out.max.push(quantize_signed(hi));
            out.rms.push((rms.clamp(0.0, 1.0) * 255.0).round() as u8);
        }
        out
    }

    pub fn len(&self) -> usize {
        self.min.len()
    }

    pub fn is_empty(&self) -> bool {
        self.min.is_empty()
    }

    /// The waveform folded (or stretched) to `width` pixel columns: the lowest min, highest max
    /// and the RMS of the columns under each pixel.
    pub fn fold(&self, width: usize) -> Vec<WavePixel> {
        let n = self.len();
        if n == 0 || width == 0 {
            return vec![WavePixel { min: 0.0, max: 0.0, rms: 0.0 }; width];
        }
        (0..width)
            .map(|px| {
                let start = px * n / width;
                self.span(start, ((px + 1) * n / width).max(start + 1).min(n))
            })
            .collect()
    }

    /// The lowest min, highest max and the RMS of columns `start..end` (a non-empty range).
    fn span(&self, start: usize, end: usize) -> WavePixel {
        let lo = self.min[start..end].iter().copied().min().unwrap_or(0);
        let hi = self.max[start..end].iter().copied().max().unwrap_or(0);
        let sq: f32 = self.rms[start..end].iter().map(|r| f32::from(*r) / 255.0).map(|r| r * r).sum();
        WavePixel { min: f32::from(lo) / 127.0, max: f32::from(hi) / 127.0, rms: (sq / (end - start) as f32).sqrt() }
    }

    /// The columns folded to `width`, stored again as columns (one level of a `WaveLevels`).
    fn folded(&self, width: usize) -> Self {
        let px = self.fold(width);
        let q = |v: f32| (v * 127.0).round() as i8;
        Self {
            min: px.iter().map(|p| q(p.min)).collect(),
            max: px.iter().map(|p| q(p.max)).collect(),
            rms: px.iter().map(|p| (p.rms.clamp(0.0, 1.0) * 255.0).round() as u8).collect(),
        }
    }

    /// The first column whose min or max is not 0 (where the sound starts), if any.
    pub fn onset(&self) -> Option<usize> {
        (0..self.len()).find(|&i| self.min[i] != 0 || self.max[i] != 0)
    }
}

/// Base columns per second of a `WaveLevels` (0.25 ms each), so an attack stays sharp at the
/// timeline's deepest zoom.
pub const LEVEL_COLUMNS_PER_SECOND: usize = 4_000;
/// The coarsest level keeps at least this many columns.
const LEVEL_MIN_COLUMNS: usize = 1_024;

/// A long waveform (the song) as min/max/RMS columns at several zoom levels: 0.25 ms columns,
/// then each level folds four columns into one. Built once off the UI thread; a frame reads only
/// the level nearest its zoom, so one pixel always folds 1 to 4 columns.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WaveLevels {
    /// The length of the audio in ms.
    pub duration_ms: f64,
    /// Level 0 is the finest.
    pub levels: Vec<WaveColumns>,
}

impl WaveLevels {
    /// The levels of interleaved `samples` (`channels` channels at `sample_rate`). Empty audio
    /// has no levels.
    pub fn from_samples(samples: &[f32], channels: usize, sample_rate: u32) -> Self {
        let frames = samples.len() / channels.max(1);
        if frames == 0 || sample_rate == 0 {
            return Self::default();
        }
        let per_column = (sample_rate as usize / LEVEL_COLUMNS_PER_SECOND).max(1);
        let mut levels = vec![WaveColumns::from_samples(samples, channels, frames.div_ceil(per_column))];
        while let Some(last) = levels.last()
            && last.len() / 4 >= LEVEL_MIN_COLUMNS
        {
            let next = last.folded(last.len().div_ceil(4));
            levels.push(next);
        }
        Self { duration_ms: frames as f64 * 1000.0 / f64::from(sample_rate), levels }
    }

    /// One pixel per entry for the `width` pixels from `start_ms`, `ms_per_px` each (times in
    /// the audio, so the song offset is already taken off). A pixel outside the audio is `None`.
    pub fn pixels(&self, start_ms: f64, ms_per_px: f64, width: usize) -> Vec<Option<WavePixel>> {
        let ms_per_px = if ms_per_px.is_finite() { ms_per_px.max(f64::EPSILON) } else { 1.0 };
        let level_ms = |w: &WaveColumns| self.duration_ms / w.len().max(1) as f64;
        // The coarsest level that still has at least one column per pixel.
        let Some(wave) = self.levels.iter().rev().find(|w| level_ms(w) <= ms_per_px).or(self.levels.first()) else {
            return vec![None; width];
        };
        let (n, col_ms) = (wave.len(), level_ms(wave));
        (0..width)
            .map(|px| {
                let t0 = start_ms + px as f64 * ms_per_px;
                let t1 = t0 + ms_per_px;
                if t1 <= 0.0 || t0 >= self.duration_ms || !t0.is_finite() {
                    return None;
                }
                let a = ((t0 / col_ms).floor().max(0.0) as usize).min(n - 1);
                let b = ((t1 / col_ms).ceil() as usize).clamp(a + 1, n);
                Some(wave.span(a, b))
            })
            .collect()
    }
}

/// A level below -60 dBFS counts as silence before the attack (the Sample Editor's and the
/// sample check's leading-silence threshold).
pub const LEAD_SILENCE_LINEAR: f32 = 0.001;

/// Where the sound starts in a sample, so the browser can warn about a hit that plays late.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AttackTimes {
    /// Silence before the first value at or above -60 dBFS, in ms.
    pub lead_ms: f32,
    /// Time from the start to the first value at or above half the peak (osu! "late impact"
    /// over 5 ms), in ms.
    pub impact_ms: f32,
}

/// The attack times of interleaved `samples`; 0 for silence or no frames.
pub fn attack_times(samples: &[f32], channels: usize, sample_rate: u32) -> AttackTimes {
    let channels = channels.max(1);
    let rate = sample_rate.max(1) as f32;
    let abs = |v: &f32| if v.is_finite() { v.abs() } else { 0.0 };
    let peak = samples.iter().map(abs).fold(0.0_f32, f32::max);
    if peak < LEAD_SILENCE_LINEAR {
        return AttackTimes::default();
    }
    let first = |level: f32| samples.iter().position(|v| abs(v) >= level).map_or(0, |i| i / channels);
    AttackTimes { lead_ms: first(LEAD_SILENCE_LINEAR) as f32 * 1000.0 / rate, impact_ms: first(peak * 0.5) as f32 * 1000.0 / rate }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attack_times_measure_the_silence_and_the_late_impact() {
        // 1 kHz rate: 12 frames of silence, a soft rise, then the peak at frame 20.
        let mut s = vec![0.0_f32; 40];
        s[12] = 0.01;
        s[16] = 0.2;
        s[20] = -0.8;
        let t = attack_times(&s, 1, 1_000);
        assert_eq!((t.lead_ms, t.impact_ms), (12.0, 20.0));
        let stereo: Vec<f32> = s.iter().flat_map(|v| [0.0, *v]).collect();
        assert_eq!(attack_times(&stereo, 2, 1_000), t, "frames, not samples");
        assert_eq!(attack_times(&[0.0001; 8], 1, 1_000), AttackTimes::default(), "silence has no attack");
        assert_eq!(attack_times(&[], 1, 0), AttackTimes::default());
    }

    #[test]
    fn a_click_lands_in_its_own_column_and_keeps_its_sign() {
        // 1,000 silent frames, a negative click at frame 500, stereo.
        let mut s = vec![0.0_f32; 2_000];
        s[1_000] = -0.5;
        s[1_001] = 0.25;
        let w = WaveColumns::from_samples(&s, 2, 100);
        assert_eq!(w.len(), 100);
        assert_eq!(w.onset(), Some(50), "frame 500 of 1,000 is column 50 of 100: no delay");
        assert_eq!(w.min[50], -64, "the negative half stays negative (-0.5 * 127 rounded away from 0)");
        assert_eq!(w.max[50], 32);
        assert!(w.rms[50] > 0);
        assert!(w.min[..50].iter().chain(&w.max[..50]).all(|v| *v == 0), "silence before the click is flat");
    }

    #[test]
    fn a_quiet_sample_never_rounds_to_zero_and_nan_counts_as_silence() {
        let w = WaveColumns::from_samples(&[0.001, f32::NAN, f32::INFINITY, -0.001], 1, 4);
        assert_eq!(w.max, [1, 0, 0, -1]);
        assert_eq!(w.min, [1, 0, 0, -1]);
    }

    #[test]
    fn fewer_frames_than_columns_fill_every_column() {
        let w = WaveColumns::from_samples(&[0.5, -0.5], 1, 8);
        assert_eq!(w.max, [64, 64, 64, 64, -64, -64, -64, -64]);
        assert_eq!(WaveColumns::from_samples(&[], 2, 3), WaveColumns { min: vec![0; 3], max: vec![0; 3], rms: vec![0; 3] });
    }

    #[test]
    fn folding_keeps_extremes_and_stretching_repeats() {
        let w = WaveColumns { min: vec![-10, 0, -127, 0], max: vec![10, 127, 0, 5], rms: vec![255, 0, 255, 0] };
        let folded = w.fold(2);
        assert_eq!(folded.len(), 2);
        assert_eq!((folded[0].min, folded[0].max), (-10.0 / 127.0, 1.0));
        assert_eq!((folded[1].min, folded[1].max), (-1.0, 5.0 / 127.0));
        assert!((folded[0].rms - (0.5_f32).sqrt()).abs() < 1e-6);
        let wide = w.fold(8);
        assert_eq!(wide[0], wide[1]);
        assert_eq!(wide[2].max, 1.0);
        assert!(WaveColumns::default().fold(3).iter().all(|p| p.max == 0.0));
    }

    #[test]
    fn song_levels_keep_a_click_in_place_at_every_zoom() {
        // 10 s at 8 kHz mono: silence, then a negative click at 2.5 s.
        let rate = 8_000;
        let mut s = vec![0.0_f32; 10 * rate as usize];
        s[20_000] = -0.75;
        let levels = WaveLevels::from_samples(&s, 1, rate);
        assert_eq!(levels.duration_ms, 10_000.0);
        assert_eq!(levels.levels[0].len(), 40_000, "0.25 ms columns");
        assert!(levels.levels.len() == 3 && levels.levels.last().unwrap().len() >= LEVEL_MIN_COLUMNS);
        for ms_per_px in [0.05, 0.3, 1.0, 5.0, 20.0] {
            let width = 200;
            let start = 2_500.0 - 100.0 * ms_per_px;
            let px = levels.pixels(start, ms_per_px, width);
            let first = px.iter().position(|p| p.is_some_and(|p| p.min < 0.0)).expect("the click shows");
            assert!((first as i64 - 100).abs() <= 1, "click at pixel {first} at {ms_per_px} ms/px");
            assert!(px[..first].iter().all(|p| p.is_some_and(|p| p.max == 0.0 && p.min == 0.0)), "flat before the attack");
            assert!((px[first].unwrap().min + 0.75).abs() < 0.01, "the click keeps its depth and sign");
        }
        let edge = levels.pixels(-10.0, 1.0, 20);
        assert!(edge[..10].iter().all(Option::is_none) && edge[10].is_some(), "before the audio is empty");
        assert!(levels.pixels(10_000.0, 1.0, 3).iter().all(Option::is_none), "after the audio is empty");
        assert!(WaveLevels::from_samples(&[], 2, 44_100).pixels(0.0, 1.0, 2).iter().all(Option::is_none));
    }
}
