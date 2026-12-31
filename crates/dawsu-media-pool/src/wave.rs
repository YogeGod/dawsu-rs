//! Waveform data: true min/max and RMS per column, so a drawing shows where the attack really starts.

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
#[path = "../../../tests/crates/dawsu-media-pool/unit/wave.rs"]
mod tests;
