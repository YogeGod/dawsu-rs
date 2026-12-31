//! The Song row's waveform and object geometry, kept pure so it is tested apart from the painter.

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
    /// Normalized peak amplitude (`0.0..=1.0`, independent of row height and vertical zoom).
    pub peak: f32,
    /// Normalized `[low, mid, high]` drum band energies (`0.0..=1.0`).
    pub bands: [f32; 3],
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
    let (low, mid, high) = (band(w_low, sum_low), band(w_mid, sum_mid), band(w_high, sum_high));
    Some(Column {
        peak_l: max_l.clamp(0.0, 1.0) * height + 0.5,
        peak_r: max_r.clamp(0.0, 1.0) * height + 0.5,
        rms_l: (sq_l / count).sqrt().clamp(0.0, 1.0) * height * 0.72,
        rms_r: (sq_r / count).sqrt().clamp(0.0, 1.0) * height * 0.72,
        colour: wave_colour(low, mid, high),
        clipped: max_l >= 0.99 || max_r >= 0.99,
        peak: max_l.max(max_r).clamp(0.0, 1.0),
        bands: [low, mid, high],
    })
}

/// The drum colors of the Song row waveform (R-SONG-WAVE-CUBASE): low band (20-100 Hz) is the
/// kick, mid band (100-2000 Hz) the snare, high band (2-12 kHz) the hi-hats. They are the sample
/// browser's role colors (`role_color`), so one drum has one color on every screen.
pub fn drum_colors() -> [Color32; 3] {
    use dawsu_application::media_facets::Role;
    let role = crate::browser::wave_paint::role_color;
    [role(Role::Kick), role(Role::Snare), role(Role::Hat)]
}

/// The Song row legend: each drum color, its name and its band.
pub fn drum_legend() -> [(&'static str, &'static str, Color32); 3] {
    let [kick, snare, hats] = drum_colors();
    [("Kick", "low", kick), ("Snare", "mid", snare), ("Hats", "high", hats)]
}

/// A column's color from its band energies (each 0-1, track-normalised), quantised to 1/16. The
/// strongest band wins clearly (each band to the 3rd power), so a column takes the color of its
/// loudest drum (`drum_colors`), and a mix sits between them. Stronger columns are more
/// opaque. Silence takes the quiet blue-grey.
pub fn wave_colour(low: f32, mid: f32, high: f32) -> Color32 {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 16.0).round() / 16.0;
    let (low, mid, high) = (q(low), q(mid), q(high));
    if low + mid + high <= 1e-4 {
        return Color32::from_rgba_unmultiplied(110, 160, 195, 71);
    }
    let (wl, wm, wh) = (low.powi(3), mid.powi(3), high.powi(3));
    let sum = if wl + wm + wh > 0.0 { wl + wm + wh } else { 1.0 };
    let mix = |k: u8, s: u8, h: u8| ((f32::from(k) * wl + f32::from(s) * wm + f32::from(h) * wh) / sum).round() as u8;
    let a = 0.55 + 0.40 * low.max(mid).max(high).clamp(0.0, 1.0);
    let [kick, snare, hats] = drum_colors();
    Color32::from_rgba_unmultiplied(
        mix(kick.r(), snare.r(), hats.r()),
        mix(kick.g(), snare.g(), hats.g()),
        mix(kick.b(), snare.b(), hats.b()),
        (a * 255.0).round() as u8,
    )
}

/// Minimum spacing between two transient lines, in waveform bins, so one attack gives one line.
pub const TRANSIENT_COOLDOWN_COLS: usize = 5;

/// Vivid, full-alpha transient line colors (`[Kick, Snare, Hats]`): punchier and higher-contrast
/// than the softer waveform fill colors (`drum_colors`) so transient markers read clearly over
/// both loud compressed mixes and dark canvas backgrounds.
pub fn transient_colors() -> [Color32; 3] {
    [
        Color32::from_rgb(0xFF, 0x8C, 0x1A), // Kick: vivid bright orange
        Color32::from_rgb(0xFF, 0x5E, 0xD2), // Snare: vivid bright rose/pink
        Color32::from_rgb(0x7A, 0xC8, 0xFF), // Hats: crisp bright sky-blue
    ]
}

/// One song-time-locked drum transient precomputed directly on raw `WaveBin`s so scrolling
/// never shifts, blinks, or changes a transient line's position or color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SongTransient {
    pub strength: f32,
    /// Index into the song's `WaveBin` array (fixed in song time).
    pub bin: usize,
    /// Signed correction from this bin’s centre to the fine waveform attack.
    pub correction_ms: f64,
    /// Dominant drum band (`0` = Kick, `1` = Snare, `2` = Hats).
    pub drum: usize,
    /// Vivid, full-alpha instrument color (`transient_colors()[drum]`).
    pub color: Color32,
}

/// Precomputes discrete song-time drum transients once from raw `WaveBin`s.
/// Uses per-band positive onset flux over a rolling local baseline plus an amplitude jump check,
/// looking ahead only for timbre. The fine waveform supplies the precise attack time.
pub fn detect_bin_transients(bins: &[WaveBin]) -> Vec<SongTransient> {
    const MIN_AMP: f32 = 0.12;
    const BASELINE_WIN: usize = 4;
    const AMP_RATIO: f32 = 1.40;
    const AMP_DELTA: f32 = 0.08;
    const BAND_FLUX_RATIO: f32 = 1.32;
    const BAND_FLUX_DELTA: f32 = 0.14;
    const MAX_PEAK_LOOKAHEAD: usize = 2;

    if bins.len() < 2 {
        return Vec::new();
    }
    let palette = transient_colors();
    let amp_of = |b: &WaveBin| b.amp_l.max(b.amp_r).clamp(0.0, 1.0);
    let bands_of = |b: &WaveBin| [b.low.clamp(0.0, 1.0), b.mid.clamp(0.0, 1.0), b.high.clamp(0.0, 1.0)];
    let mut out = Vec::new();
    let mut i = 1;
    while i < bins.len() {
        let cur_amp = amp_of(&bins[i]);
        if cur_amp < MIN_AMP {
            i += 1;
            continue;
        }
        let prev_amp = amp_of(&bins[i - 1]);
        let cur_bands = bands_of(&bins[i]);
        let prev_bands = bands_of(&bins[i - 1]);
        let win_start = i.saturating_sub(BASELINE_WIN);
        let win = &bins[win_start..i];
        let inv_n = 1.0 / win.len() as f32;
        let amp_base = win.iter().map(amp_of).sum::<f32>() * inv_n;
        let amp_jump = cur_amp > prev_amp && cur_amp > amp_base * AMP_RATIO + AMP_DELTA;

        let mut band_flux = [0.0f32; 3];
        let mut best_band: Option<(usize, f32)> = None;
        for b in 0..3 {
            let cur_e = cur_amp * cur_bands[b];
            let prev_e = prev_amp * prev_bands[b];
            let base_e = win.iter().map(|wb| amp_of(wb) * bands_of(wb)[b]).sum::<f32>() * inv_n;
            let flux = cur_e - base_e;
            band_flux[b] = flux.max(0.0);
            if cur_e > prev_e && flux >= BAND_FLUX_DELTA && cur_e > base_e * BAND_FLUX_RATIO + 0.03 && best_band.is_none_or(|(_, best)| flux > best) {
                best_band = Some((b, flux));
            }
        }

        if amp_jump || best_band.is_some() {
            let mut peak = i;
            let limit = (i + MAX_PEAK_LOOKAHEAD).min(bins.len() - 1);
            let track_band = best_band.map(|(b, _)| b);
            while peak < limit {
                let a0 = amp_of(&bins[peak]);
                let a1 = amp_of(&bins[peak + 1]);
                let climbing = match track_band {
                    Some(b) => a1 * bands_of(&bins[peak + 1])[b] > a0 * bands_of(&bins[peak])[b],
                    None => a1 > a0,
                };
                if climbing {
                    peak += 1;
                } else {
                    break;
                }
            }
            let peak_bands = bands_of(&bins[peak]);
            let raw_drum = track_band.unwrap_or_else(|| dominant_drum(peak_bands));
            let drum = refine_transient_drum(raw_drum, band_flux, peak_bands);
            // Look ahead for the drum colour only. The line belongs at the attack.
            out.push(SongTransient { strength: cur_amp, bin: i, correction_ms: 0., drum, color: palette[drum] });
            // Distinct low and high attacks with a quiet middle can be a kick plus hats.
            // Keep a broadband snare as a single estimate.
            let weaker = band_flux[0].min(band_flux[2]);
            if drum != 1 && weaker >= BAND_FLUX_DELTA && weaker >= band_flux[0].max(band_flux[2]) * 0.65 && band_flux[1] < weaker * 0.4 {
                let other = 2 - drum;
                out.push(SongTransient { strength: cur_amp, bin: i, correction_ms: 0., drum: other, color: palette[other] });
            }
            i = peak + TRANSIENT_COOLDOWN_COLS;
        } else {
            i += 1;
        }
    }
    out
}

/// Refines Kick (`0`) vs Snare (`1`) for waveform transient markers: a snare hit in a dense mix
/// snaps simultaneously in `mid` (shell/crack) and `high` (snare wires), so even when a bass note
/// or low-end thump nudges `low` flux slightly higher than `mid` alone, combined `mid + high`
/// transient snap identifies it as a Snare instead of a Kick.
fn refine_transient_drum(raw_drum: usize, flux: [f32; 3], peak_bands: [f32; 3]) -> usize {
    if raw_drum == 0 {
        let snare_snap = flux[1] >= 0.08 && flux[2] >= 0.08 && (flux[1] + flux[2]) > flux[0] * 1.15;
        let mid_wire_body = flux[1] >= flux[0] * 0.72 && (peak_bands[1] + peak_bands[2] * 0.55) > peak_bands[0] * 1.15;
        if snare_snap || mid_wire_body {
            return 1;
        }
    }
    raw_drum
}

/// Dominant drum band for normalized `[low, mid, high]` energies: `0` = Kick, `1` = Snare, `2` = Hats.
pub fn dominant_drum(bands: [f32; 3]) -> usize {
    if bands[0] >= bands[1] && bands[0] >= bands[2] {
        0
    } else if bands[1] >= bands[2] {
        1
    } else {
        2
    }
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
        let (low, mid, high) = (band(self.w_low, self.sum_low), band(self.w_mid, self.sum_mid), band(self.w_high, self.sum_high));
        Some(Column {
            peak_l: self.max_l.clamp(0.0, 1.0) * height + 0.5,
            peak_r: self.max_r.clamp(0.0, 1.0) * height + 0.5,
            rms_l: (self.sq_l / count).sqrt().clamp(0.0, 1.0) * height * 0.72,
            rms_r: (self.sq_r / count).sqrt().clamp(0.0, 1.0) * height * 0.72,
            colour: wave_colour(low, mid, high),
            clipped: self.max_l >= 0.99 || self.max_r >= 0.99,
            peak: self.max_l.max(self.max_r).clamp(0.0, 1.0),
            bands: [low, mid, high],
        })
    }
}

/// Power-of-2 pyramid over `WaveBin`s, so a zoomed-out column merges a few buckets plus the raw
/// bins at its edges, and the drum transients precomputed in song time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WaveMipmap {
    len: usize,
    /// `levels[k]` holds buckets of `2^(k+1)` raw bins (`levels[0]` = 2-bin buckets, etc.).
    levels: Vec<Vec<MipBin>>,
    /// Song-time-locked discrete drum transients sorted by `bin`.
    pub transients: Vec<SongTransient>,
    pub stem_guides: Option<std::sync::Arc<(f64, Vec<SongTransient>)>>,
}

impl WaveMipmap {
    pub fn guide_lines(&self, duration_ms: f64) -> (f64, &[SongTransient]) {
        match self.stem_guides.as_deref() {
            Some((scale, hits)) => (*scale, hits),
            None => (duration_ms / self.len.max(1) as f64, &self.transients),
        }
    }

    pub fn stem_lines(bins: &[WaveBin], levels: &dawsu_application::WaveLevels) -> (f64, Vec<SongTransient>) {
        let mut guide = Self { len: bins.len(), transients: detect_bin_transients(bins), ..Self::default() };
        guide.refine_attacks(levels);
        (levels.duration_ms / bins.len().max(1) as f64, guide.transients)
    }

    /// Resolve each coarse spectral candidate once, using the waveform already decoded by the
    /// worker. Compare 2 ms of rising energy to the preceding 5 ms, independent of screen zoom.
    pub fn refine_attacks(&mut self, levels: &dawsu_application::WaveLevels) {
        let Some(fine) = levels.levels.first() else { return };
        let rms = &fine.rms;
        if rms.is_empty() || self.len == 0 || levels.duration_ms <= 0. {
            return;
        }
        let ms = levels.duration_ms / rms.len() as f64;
        let bin_ms = levels.duration_ms / self.len as f64;
        // Never allow adjacent candidates to trade places.
        let reach = (bin_ms * (TRANSIENT_COOLDOWN_COLS as f64 * 0.5)).min(18.);
        let back = (5. / ms).round().max(1.) as usize;
        let ahead = (2. / ms).round().max(1.) as usize;
        if rms.len() < back + ahead {
            return;
        }
        let sum = |xs: &[u8]| xs.iter().map(|&x| i64::from(x)).sum::<i64>();
        for hit in &mut self.transients {
            let centre = (hit.bin as f64 + 0.5) * bin_ms;
            let lo = (((centre - reach) / ms).ceil() as usize).max(back);
            let hi = (((centre + reach) / ms).floor() as usize).min(rms.len() - ahead);
            if lo > hi {
                continue;
            }
            let mut past = sum(&rms[lo - back..lo]);
            let mut next = sum(&rms[lo..lo + ahead]);
            let mut best = 0;
            for k in lo..=hi {
                let rise = next * back as i64 - past * ahead as i64;
                if rise > best {
                    best = rise;
                    hit.correction_ms = k as f64 * ms - centre;
                }
                if k < hi {
                    past += i64::from(rms[k]) - i64::from(rms[k - back]);
                    next += i64::from(rms[k + ahead]) - i64::from(rms[k]);
                }
            }
        }
    }

    pub fn build(bins: &[WaveBin]) -> Self {
        let len = bins.len();
        let transients = detect_bin_transients(bins);
        if len < 4 {
            return Self { len, levels: Vec::new(), transients, stem_guides: None };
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
        Self { len, levels, transients, stem_guides: None }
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
        // The largest power-of-2 stride <= span / 2: at most 4 buckets, plus under one stride of raw bins per edge.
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

/// Fast O(1) content fingerprint over `WaveBin`s (length + up to 16 evenly-spaced bins)
/// to prevent stale `WaveMipmap` reuse if a new `Vec<WaveBin>` is allocated at the same address.
pub fn wave_fingerprint(bins: &[WaveBin]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ (bins.len() as u64);
    let mix = |h: &mut u64, v: u32| {
        *h ^= u64::from(v);
        *h = h.wrapping_mul(0x0100_0000_01b3);
    };
    if !bins.is_empty() {
        let samples = bins.len().min(16);
        let last = bins.len() - 1;
        for i in 0..samples {
            let idx = if samples <= 1 { 0 } else { i * last / (samples - 1) };
            let b = &bins[idx];
            mix(&mut h, b.amp_l.to_bits());
            mix(&mut h, b.amp_r.to_bits());
            mix(&mut h, b.low.to_bits());
            mix(&mut h, b.mid.to_bits());
            mix(&mut h, b.high.to_bits());
        }
    }
    h
}

/// Fast O(1) content fingerprint over `Song::points` (length + up to 16 evenly-spaced entries)
/// so `RenderCache` invalidates `node_radii` and `overview_bins` if `song.points` changes within
/// the same `document_generation` (for example HS-mode edits rebuilt when async audio arrives).
pub fn points_fingerprint(points: &[(&'static str, f64, usize)]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ (points.len() as u64);
    let mix = |h: &mut u64, v: u64| {
        *h ^= v;
        *h = h.wrapping_mul(0x0100_0000_01b3);
    };
    if !points.is_empty() {
        let samples = points.len().min(16);
        let last = points.len() - 1;
        for i in 0..samples {
            let idx = if samples <= 1 { 0 } else { i * last / (samples - 1) };
            let (kind, time, object) = points[idx];
            mix(&mut h, u64::from(kind.as_bytes().first().copied().unwrap_or(0)));
            mix(&mut h, time.to_bits());
            mix(&mut h, object as u64);
        }
    }
    h
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/wave.rs"]
mod tests;
