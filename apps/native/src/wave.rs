//! The song row as Tauri paints it (`waveform`, `blendWaveColour`, `nodeRadii` and `drawGameplay`
//! in `ui/src/editor/canvas.js`; `trackShade` and the object constants in `helpers.js`): the pure
//! parts, so they are tested apart from the painter.

use dawsu_application::WaveBin;
use eframe::egui::Color32;

/// `objectSize` and `objectWhite`: an object's diameter in the Song row and its colour without a
/// combo colour.
pub const OBJECT_SIZE: f32 = 34.0;
pub const OBJECT_WHITE: Color32 = Color32::from_rgb(0xe6, 0xee, 0xf2);

/// One pixel column of the waveform: its peaks above and below the centre, the RMS core and the
/// colour of its bands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    pub peak_l: f32,
    pub peak_r: f32,
    pub rms_l: f32,
    pub rms_r: f32,
    pub colour: Color32,
    pub clipped: bool,
}

/// The column over bins `a..b`, `height` px each way at full scale.
pub fn column(bins: &[WaveBin], height: f32) -> Option<Column> {
    if bins.is_empty() {
        return None;
    }
    let (mut max_l, mut max_r, mut sq_l, mut sq_r) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let (mut w_low, mut w_mid, mut w_high, mut w_amp) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let (mut sum_low, mut sum_mid, mut sum_high) = (0.0f32, 0.0f32, 0.0f32);
    for bin in bins {
        let (l, r) = (bin.amp_l, bin.amp_r);
        max_l = max_l.max(l);
        max_r = max_r.max(r);
        sq_l += l * l;
        sq_r += r * r;
        let amp = l.max(r);
        w_low += bin.low * amp;
        w_mid += bin.mid * amp;
        w_high += bin.high * amp;
        w_amp += amp;
        sum_low += bin.low;
        sum_mid += bin.mid;
        sum_high += bin.high;
    }
    let count = bins.len() as f32;
    let band = |weighted: f32, sum: f32| if w_amp > 1e-4 { weighted / w_amp } else { sum / count };
    Some(Column {
        peak_l: max_l.clamp(0.0, 1.0) * height + 0.5,
        peak_r: max_r.clamp(0.0, 1.0) * height + 0.5,
        rms_l: (sq_l / count).sqrt().clamp(0.0, 1.0) * height * 0.72,
        rms_r: (sq_r / count).sqrt().clamp(0.0, 1.0) * height * 0.72,
        colour: wave_colour(band(w_low, sum_low), band(w_mid, sum_mid), band(w_high, sum_high)),
        clipped: max_l >= 0.99 || max_r >= 0.99,
    })
}

/// `lazerWaveColour`: the bands quantised to 1/16, then `blendWaveColour`: low red, mid cyan, high
/// gold, weighted by each band to the 1.35th power; stronger columns are more opaque.
pub fn wave_colour(low: f32, mid: f32, high: f32) -> Color32 {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 16.0).round() / 16.0;
    let (low, mid, high) = (q(low), q(mid), q(high));
    if low + mid + high <= 1e-4 {
        return Color32::from_rgba_unmultiplied(110, 160, 195, 71);
    }
    let (wl, wm, wh) = (low.powf(1.35), mid.powf(1.35), high.powf(1.35));
    let sum = if wl + wm + wh > 0.0 { wl + wm + wh } else { 1.0 };
    let r = (255.0 * wl + 32.0 * wm + 255.0 * wh) / sum;
    let g = (62.0 * wl + 216.0 * wm + 244.0 * wh) / sum;
    let b = (48.0 * wl + 206.0 * wm + 196.0 * wh) / sum;
    let a = 0.55 + 0.40 * low.max(mid).max(high).clamp(0.0, 1.0);
    Color32::from_rgba_unmultiplied(r.round() as u8, g.round() as u8, b.round() as u8, (a * 255.0).round() as u8)
}

/// `trackShade`: a slider track's fill, the combo colour 38 % of the way from #111111.
pub fn track_shade(colour: Color32) -> Color32 {
    let shade = |c: u8| (17.0 + (f32::from(c) - 17.0) * 0.38).round() as u8;
    Color32::from_rgb(shade(colour.r()), shade(colour.g()), shade(colour.b()))
}

/// A `#rrggbb` combo colour, or none for anything else.
pub fn hex_colour(text: &str) -> Option<Color32> {
    let hex = text.strip_prefix('#').filter(|h| h.len() == 6)?;
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some(Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8))
}

/// `nodeRadii`: a slider's first node is its head; its last is the tail; nodes between are repeats,
/// drawn at the track's width. Returns (radius, head) for each point, in order.
pub fn node_radii(points: &[(&'static str, f64, usize)], diameter: f32) -> Vec<(f32, bool)> {
    let mut ends: std::collections::HashMap<usize, (f64, f64)> = std::collections::HashMap::new();
    for &(kind, time, object) in points {
        if kind == "slider" {
            let e = ends.entry(object).or_insert((time, time));
            *e = (e.0.min(time), e.1.max(time));
        }
    }
    points
        .iter()
        .map(|&(kind, time, object)| {
            let slider = if kind == "slider" { ends.get(&object).copied() } else { None };
            let repeat = slider.is_some_and(|(first, last)| time != first && time != last);
            (if repeat { diameter * 0.66 / 2.0 } else { diameter / 2.0 }, slider.is_none_or(|(first, _)| time == first))
        })
        .collect()
}

/// Power-of-2 waveform LOD bucket preserving exact peak, RMS, and band-weighted sums.
#[derive(Clone, Copy, Debug, PartialEq)]
struct MipBin {
    max_l: f32,
    max_r: f32,
    sq_l: f32,
    sq_r: f32,
    w_low: f32,
    w_mid: f32,
    w_high: f32,
    w_amp: f32,
    sum_low: f32,
    sum_mid: f32,
    sum_high: f32,
    count: u32,
}

impl MipBin {
    const ZERO: Self = Self {
        max_l: 0.0,
        max_r: 0.0,
        sq_l: 0.0,
        sq_r: 0.0,
        w_low: 0.0,
        w_mid: 0.0,
        w_high: 0.0,
        w_amp: 0.0,
        sum_low: 0.0,
        sum_mid: 0.0,
        sum_high: 0.0,
        count: 0,
    };

    fn from_bin(bin: &WaveBin) -> Self {
        let (l, r) = (bin.amp_l, bin.amp_r);
        let amp = l.max(r);
        Self {
            max_l: l,
            max_r: r,
            sq_l: l * l,
            sq_r: r * r,
            w_low: bin.low * amp,
            w_mid: bin.mid * amp,
            w_high: bin.high * amp,
            w_amp: amp,
            sum_low: bin.low,
            sum_mid: bin.mid,
            sum_high: bin.high,
            count: 1,
        }
    }

    fn merge(&mut self, other: &Self) {
        self.max_l = self.max_l.max(other.max_l);
        self.max_r = self.max_r.max(other.max_r);
        self.sq_l += other.sq_l;
        self.sq_r += other.sq_r;
        self.w_low += other.w_low;
        self.w_mid += other.w_mid;
        self.w_high += other.w_high;
        self.w_amp += other.w_amp;
        self.sum_low += other.sum_low;
        self.sum_mid += other.sum_mid;
        self.sum_high += other.sum_high;
        self.count += other.count;
    }

    fn into_column(self, height: f32) -> Option<Column> {
        if self.count == 0 {
            return None;
        }
        let count = self.count as f32;
        let band = |weighted: f32, sum: f32| if self.w_amp > 1e-4 { weighted / self.w_amp } else { sum / count };
        Some(Column {
            peak_l: self.max_l.clamp(0.0, 1.0) * height + 0.5,
            peak_r: self.max_r.clamp(0.0, 1.0) * height + 0.5,
            rms_l: (self.sq_l / count).sqrt().clamp(0.0, 1.0) * height * 0.72,
            rms_r: (self.sq_r / count).sqrt().clamp(0.0, 1.0) * height * 0.72,
            colour: wave_colour(band(self.w_low, self.sum_low), band(self.w_mid, self.sum_mid), band(self.w_high, self.sum_high)),
            clipped: self.max_l >= 0.99 || self.max_r >= 0.99,
        })
    }
}

/// Power-of-2 LOD mipmap pyramid over `WaveBin`s for O(1) zoomed-out waveform queries.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WaveMipmap {
    len: usize,
    /// `levels[k]` holds buckets of `2^(k+1)` raw bins (`levels[0]` = 2-bin buckets, etc.).
    levels: Vec<Vec<MipBin>>,
}

impl WaveMipmap {
    pub fn build(bins: &[WaveBin]) -> Self {
        let len = bins.len();
        if len < 4 {
            return Self { len, levels: Vec::new() };
        }
        let mut levels: Vec<Vec<MipBin>> = Vec::new();
        // Level 0: pairs of raw bins (stride = 2).
        let mut prev: Vec<MipBin> = bins
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| {
                let mut acc = MipBin::from_bin(&pair[0]);
                acc.merge(&MipBin::from_bin(&pair[1]));
                acc
            })
            .collect();
        while prev.len() >= 2 {
            let next: Vec<MipBin> = prev
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| {
                    let mut acc = pair[0];
                    acc.merge(&pair[1]);
                    acc
                })
                .collect();
            levels.push(prev);
            prev = next;
        }
        if !prev.is_empty() {
            levels.push(prev);
        }
        Self { len, levels }
    }

    /// Computes the exact waveform column for raw bin range `a..b` using the highest
    /// power-of-2 mip level that fits inside the span.
    pub fn column_range(&self, bins: &[WaveBin], a: usize, b: usize, height: f32) -> Option<Column> {
        let end = b.min(bins.len());
        if a >= end {
            return None;
        }
        let span = end - a;
        if span <= 4 || self.levels.is_empty() || self.len != bins.len() {
            return column(&bins[a..end], height);
        }
        // Pick the largest power-of-2 stride <= span / 2 (so we scan <= 4 mip buckets + tiny edges).
        let target_shift = (usize::BITS - 1 - (span / 2).leading_zeros()) as usize;
        let level_idx = target_shift.saturating_sub(1).min(self.levels.len() - 1);
        let stride = 1usize << (level_idx + 1);
        let level = &self.levels[level_idx];

        let first_bucket = a.div_ceil(stride);
        let last_bucket = (end / stride).min(level.len());
        if first_bucket >= last_bucket {
            return column(&bins[a..end], height);
        }

        let mut acc = MipBin::ZERO;
        let left_end = (first_bucket * stride).min(end);
        for bin in &bins[a..left_end] {
            acc.merge(&MipBin::from_bin(bin));
        }
        for mip in &level[first_bucket..last_bucket] {
            acc.merge(mip);
        }
        let right_start = last_bucket * stride;
        for bin in &bins[right_start..end] {
            acc.merge(&MipBin::from_bin(bin));
        }
        acc.into_column(height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bin(amp: f32, low: f32, mid: f32, high: f32) -> WaveBin {
        WaveBin { peak: amp, low, mid, high, amp_l: amp, amp_r: amp, true_peak: amp }
    }

    /// A pure mid column is cyan; its peak and RMS follow `waveform`'s scale.
    #[test]
    fn a_column_takes_its_bands_colour_and_scale() {
        let c = column(&[bin(0.5, 0.0, 1.0, 0.0), bin(0.5, 0.0, 1.0, 0.0)], 40.0).expect("bins");
        assert_eq!((c.peak_l, c.peak_r), (20.5, 20.5));
        assert!(!c.clipped);
        assert!(column(&[bin(1.0, 0.5, 0.5, 0.0)], 40.0).unwrap().clipped);
        assert!((c.rms_l - 14.4).abs() < 1e-4);
        assert_eq!(c.colour, Color32::from_rgba_unmultiplied(32, 216, 206, 242));
        assert_eq!(column(&[], 40.0), None);
        // Silence takes the quiet blue.
        assert_eq!(wave_colour(0.0, 0.0, 0.0), Color32::from_rgba_unmultiplied(110, 160, 195, 71));
    }

    #[test]
    fn tracks_shade_and_colours_parse() {
        assert_eq!(track_shade(Color32::WHITE), Color32::from_rgb(107, 107, 107));
        assert_eq!(hex_colour("#ff8000"), Some(Color32::from_rgb(255, 128, 0)));
        assert_eq!(hex_colour("red"), None);
    }

    /// A slider's head is full size and carries the number; its repeat is track-sized; its tail
    /// is full size without the number; a circle is a head.
    #[test]
    fn slider_nodes_take_their_radii() {
        let points = [("circle", 0.0, 0), ("slider", 100.0, 1), ("slider", 200.0, 1), ("slider", 300.0, 1)];
        assert_eq!(node_radii(&points, 34.0), vec![(17.0, true), (17.0, true), (34.0 * 0.66 / 2.0, false), (17.0, false)]);
    }
}
