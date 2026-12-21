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

/// Whether a column starts a hit: its height jumps well over the column before it.
#[cfg(test)]
pub fn is_onset(prev_height: f32, height: f32) -> bool {
    height >= 4.0 && height > prev_height * 1.6 + 2.0
}

/// Minimum pixel-column spacing between two discrete transient lines so one attack never smears
/// across adjacent columns.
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

/// One rendered waveform column fed to [`detect_transients`].
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransientColumn {
    /// Screen X center of the column.
    pub x: f32,
    /// Top Y of the waveform peak in this column (clamped to `song_row`).
    pub top: f32,
    /// Bottom Y of the waveform peak in this column (clamped to `song_row`).
    pub bottom: f32,
    /// Normalized peak amplitude (`0.0..=1.0`, independent of vertical zoom).
    pub amp: f32,
    /// Normalized `[low, mid, high]` drum band energies (`0.0..=1.0`).
    pub bands: [f32; 3],
}

/// One discrete transient marker to draw on the waveform.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransientLine {
    /// Column index into the input slice.
    pub column: usize,
    /// Screen X center of the transient line.
    pub x: f32,
    /// Vertical span (`top..=bottom`) on the waveform, strictly within `song_row`.
    pub top: f32,
    pub bottom: f32,
    /// Dominant drum band (`0` = Kick, `1` = Snare, `2` = Hats).
    pub drum: usize,
    /// Vivid, full-alpha instrument color (`transient_colors()[drum]`).
    pub color: Color32,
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

/// Detects discrete drum transients across rendered waveform columns using per-band positive
/// onset flux over a short local rolling baseline (catching kicks, snares, and hats even inside
/// loud compressed mixes) plus an overall amplitude jump check for silence-to-attack hits.
/// Returns at most one line per attack, colored by the triggering drum band (`transient_colors()`).
#[cfg(test)]
pub fn detect_transients(columns: &[TransientColumn]) -> Vec<TransientLine> {
    const MIN_AMP: f32 = 0.12;
    const BASELINE_WIN: usize = 4;
    const AMP_RATIO: f32 = 1.40;
    const AMP_DELTA: f32 = 0.08;
    const BAND_FLUX_RATIO: f32 = 1.32;
    const BAND_FLUX_DELTA: f32 = 0.14;
    const MAX_PEAK_LOOKAHEAD: usize = 2;

    if columns.len() < 2 {
        return Vec::new();
    }
    let palette = transient_colors();
    let mut out = Vec::new();
    let mut i = 1;
    while i < columns.len() {
        let prev = &columns[i - 1];
        let cur = &columns[i];
        if cur.amp < MIN_AMP {
            i += 1;
            continue;
        }
        let win_start = i.saturating_sub(BASELINE_WIN);
        let win = &columns[win_start..i];
        let inv_n = 1.0 / win.len() as f32;
        let amp_base = win.iter().map(|c| c.amp).sum::<f32>() * inv_n;
        let amp_jump = cur.amp > prev.amp && cur.amp > amp_base * AMP_RATIO + AMP_DELTA;

        let mut best_band: Option<(usize, f32)> = None;
        for b in 0..3 {
            let cur_e = cur.amp * cur.bands[b];
            let prev_e = prev.amp * prev.bands[b];
            let base_e = win.iter().map(|c| c.amp * c.bands[b]).sum::<f32>() * inv_n;
            let flux = cur_e - base_e;
            if cur_e > prev_e && flux >= BAND_FLUX_DELTA && cur_e > base_e * BAND_FLUX_RATIO + 0.03 && best_band.is_none_or(|(_, best_flux)| flux > best_flux) {
                best_band = Some((b, flux));
            }
        }

        if amp_jump || best_band.is_some() {
            // Walk at most 2 columns forward while the attack is still climbing so a 2-3 px ramp
            // places ONE crisp line on the attack's peak instead of smearing across columns.
            let mut peak = i;
            let limit = (i + MAX_PEAK_LOOKAHEAD).min(columns.len() - 1);
            let track_band = best_band.map(|(b, _)| b);
            while peak < limit {
                let climbing = match track_band {
                    Some(b) => columns[peak + 1].amp * columns[peak + 1].bands[b] > columns[peak].amp * columns[peak].bands[b],
                    None => columns[peak + 1].amp > columns[peak].amp,
                };
                if climbing {
                    peak += 1;
                } else {
                    break;
                }
            }
            let hit = &columns[peak];
            let drum = track_band.unwrap_or_else(|| dominant_drum(hit.bands));
            out.push(TransientLine { column: peak, x: hit.x, top: hit.top, bottom: hit.bottom, drum, color: palette[drum] });
            i = peak + TRANSIENT_COOLDOWN_COLS;
        } else {
            i += 1;
        }
    }
    out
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

/// Power-of-2 LOD mipmap pyramid over `WaveBin`s for O(1) zoomed-out waveform queries, plus
/// song-time-locked precomputed drum transients (`transients`).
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
mod tests {
    use super::*;

    fn bin(amp: f32, low: f32, mid: f32, high: f32) -> WaveBin {
        WaveBin { peak: amp, low, mid, high, amp_l: amp, amp_r: amp, true_peak: amp }
    }

    /// A pure mid column takes the snare blue; its peak and RMS follow `waveform`'s scale.
    #[test]
    fn a_column_takes_its_bands_colour_and_scale() {
        let c = column(&[bin(0.5, 0.0, 1.0, 0.0), bin(0.5, 0.0, 1.0, 0.0)], 40.0).expect("bins");
        assert_eq!((c.peak_l, c.peak_r), (20.5, 20.5));
        assert!(!c.clipped);
        assert!(column(&[bin(1.0, 0.5, 0.5, 0.0)], 40.0).unwrap().clipped);
        assert!((c.rms_l - 14.4).abs() < 1e-4);
        let snare = drum_colors()[1];
        assert_eq!(c.colour, Color32::from_rgba_unmultiplied(snare.r(), snare.g(), snare.b(), 242));
        assert_eq!(column(&[], 40.0), None);
        // Silence takes the quiet blue.
        assert_eq!(wave_colour(0.0, 0.0, 0.0), Color32::from_rgba_unmultiplied(110, 160, 195, 71));
    }

    /// Synthetic kick, snare and hat columns (one band strong, the others weak, as `analyse` gives
    /// for a 60 Hz thump, a 200 Hz-2 kHz crack and 8 kHz noise) each take their own drum color.
    #[test]
    fn kick_snare_and_hat_columns_take_distinct_drum_colors() {
        let kick = column(&[bin(0.8, 1.0, 0.2, 0.05)], 40.0).unwrap().colour;
        let snare = column(&[bin(0.7, 0.25, 0.9, 0.3)], 40.0).unwrap().colour;
        let hat = column(&[bin(0.4, 0.05, 0.2, 0.85)], 40.0).unwrap().colour;
        // The hue without its opacity (Color32 keeps premultiplied channels).
        let near = |c: Color32, d: Color32| {
            let [r, g, b, _] = c.to_srgba_unmultiplied();
            (i32::from(r) - i32::from(d.r())).abs() + (i32::from(g) - i32::from(d.g())).abs() + (i32::from(b) - i32::from(d.b())).abs() < 40
        };
        let [k, s, h] = drum_colors();
        assert!(near(kick, k), "kick {kick:?}");
        assert!(near(snare, s), "snare {snare:?}");
        assert!(near(hat, h), "hat {hat:?}");
        // The Song row uses the sample browser's drum colors.
        use dawsu_application::media_facets::Role;
        let role = crate::browser::wave_paint::role_color;
        assert_eq!([k, s, h], [role(Role::Kick), role(Role::Snare), role(Role::Hat)]);
        // The three legend colors are far apart in hue (at least 60 degrees).
        let hue = |c: Color32| {
            let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| f32::from(v) / 255.0);
            let (max, min) = (r.max(g).max(b), r.min(g).min(b));
            let d = max - min;
            let h = if max == r {
                ((g - b) / d).rem_euclid(6.0)
            } else if max == g {
                (b - r) / d + 2.0
            } else {
                (r - g) / d + 4.0
            };
            h * 60.0
        };
        let legend = drum_legend();
        for (i, a) in legend.iter().enumerate() {
            for b in &legend[i + 1..] {
                let gap = (hue(a.2) - hue(b.2)).abs();
                let gap = gap.min(360.0 - gap);
                assert!(gap >= 60.0, "{} vs {}: {gap:.0} degrees", a.0, b.0);
            }
        }
    }

    /// Each drum color, at the opacity of a half-strong column, reads at 3:1 or more on the canvas
    /// of every built-in color scheme.
    #[test]
    fn drum_colors_read_on_every_color_scheme() {
        for (scheme, name, _) in crate::schemes::SCHEMES {
            let canvas = crate::schemes::parse_css_color(&crate::schemes::base_palette(scheme)["canvas"]).expect("canvas color");
            for (drum, _, colour) in drum_legend() {
                let over = |c: u8, bg: u8| (0.75 * f32::from(c) + 0.25 * f32::from(bg)).round() as u8;
                let shown = Color32::from_rgb(over(colour.r(), canvas.r()), over(colour.g(), canvas.g()), over(colour.b(), canvas.b()));
                let ratio = crate::schemes::contrast32(shown, canvas);
                assert!(ratio >= 3.0, "{drum} on {name}: {ratio:.2}");
            }
        }
    }

    #[test]
    fn an_onset_is_a_clear_jump_over_the_column_before() {
        assert!(is_onset(2.0, 30.0));
        assert!(!is_onset(28.0, 30.0), "a steady level is no onset");
        assert!(!is_onset(0.0, 2.0), "a tiny column is no onset");
    }

    #[test]
    fn drum_marker_tracks_the_attack_instead_of_the_later_peak() {
        let mut bins = vec![bin(0., 0., 0., 0.); 20];
        for (i, amp) in [0.45, 0.65, 0.9, 1.].into_iter().enumerate() {
            bins[8 + i] = bin(amp, 1., 0., 0.);
        }
        assert_eq!(detect_bin_transients(&bins)[0].bin, 8);
    }

    #[test]
    fn a_single_sharp_kick_attack_produces_one_orange_transient_line() {
        let col = |i: usize, amp: f32, bands: [f32; 3]| TransientColumn { x: 100.0 + i as f32, top: 40.0 - amp * 30.0, bottom: 40.0 + amp * 30.0, amp, bands };
        let kick_bands = [1.0, 0.15, 0.05];
        // Sharp 1-column kick attack with exponential decay.
        let mut sharp: Vec<TransientColumn> = (0..40)
            .map(|i| {
                let amp = if i < 15 { 0.03 } else { 0.92 * 0.82_f32.powi((i - 15) as i32) };
                col(i, amp, kick_bands)
            })
            .collect();
        let lines = detect_transients(&sharp);
        assert_eq!(lines.len(), 1, "one sharp kick attack must yield exactly 1 transient line: {lines:?}");
        assert_eq!(lines[0].column, 15);
        assert_eq!(lines[0].drum, 0, "kick is dominant low band");
        assert_eq!(lines[0].color, transient_colors()[0], "kick transient line uses vivid orange Kick color");
        assert_eq!(lines[0].color.a(), 255, "transient line must be full alpha");

        // 2-column ramped attack still yields exactly 1 line (not smeared across adjacent columns).
        sharp[15] = col(15, 0.48, kick_bands);
        sharp[16] = col(16, 0.95, kick_bands);
        sharp[17] = col(17, 0.72, kick_bands);
        let ramped = detect_transients(&sharp);
        assert_eq!(ramped.len(), 1, "ramped kick attack must not smear into multiple lines: {ramped:?}");
        assert_eq!(ramped[0].column, 16);
        assert_eq!(ramped[0].color, transient_colors()[0]);
    }

    #[test]
    fn a_steady_tone_produces_no_transient_lines() {
        let steady: Vec<TransientColumn> =
            (0..120).map(|i| TransientColumn { x: i as f32, top: 10.0, bottom: 70.0, amp: 0.8, bands: [0.2, 0.85, 0.1] }).collect();
        assert!(detect_transients(&steady).is_empty(), "a steady tone must produce 0 false transient lines");
    }

    #[test]
    fn distinct_drum_attacks_take_their_instrument_colors() {
        let mut cols: Vec<TransientColumn> =
            (0..80).map(|i| TransientColumn { x: i as f32, top: 39.0, bottom: 41.0, amp: 0.02, bands: [0.0, 0.0, 0.0] }).collect();
        for (at, bands) in [(10, [1.0, 0.1, 0.05]), (35, [0.1, 0.95, 0.2]), (60, [0.05, 0.15, 0.9])] {
            cols[at] = TransientColumn { x: at as f32, top: 10.0, bottom: 70.0, amp: 0.85, bands };
            cols[at + 1] = TransientColumn { x: (at + 1) as f32, top: 20.0, bottom: 60.0, amp: 0.55, bands };
        }
        let lines = detect_transients(&cols);
        assert_eq!(lines.len(), 3);
        let [kick, snare, hats] = transient_colors();
        assert_eq!([lines[0].color, lines[1].color, lines[2].color], [kick, snare, hats]);
    }

    #[test]
    fn loud_compressed_mix_detects_kick_snare_and_hat_bursts_without_false_positives() {
        // Brickwalled continuous guitars/mix (~0.84 amp throughout) with discrete drum bursts.
        let mut cols: Vec<TransientColumn> =
            (0..100).map(|i| TransientColumn { x: i as f32, top: 6.0, bottom: 78.0, amp: 0.84, bands: [0.18, 0.70, 0.22] }).collect();
        // Kick burst at 20 (low jumps while mid stays dominant/high).
        cols[20] = TransientColumn { x: 20.0, top: 2.0, bottom: 82.0, amp: 0.93, bands: [0.76, 0.68, 0.20] };
        cols[21] = TransientColumn { x: 21.0, top: 4.0, bottom: 80.0, amp: 0.88, bands: [0.45, 0.69, 0.21] };
        // Snare crack at 45 (mid jumps over guitar floor).
        cols[45] = TransientColumn { x: 45.0, top: 2.0, bottom: 82.0, amp: 0.95, bands: [0.18, 0.96, 0.26] };
        cols[46] = TransientColumn { x: 46.0, top: 5.0, bottom: 79.0, amp: 0.86, bands: [0.18, 0.78, 0.23] };
        // Cymbal/hat burst at 70 (high jumps).
        cols[70] = TransientColumn { x: 70.0, top: 4.0, bottom: 80.0, amp: 0.90, bands: [0.18, 0.68, 0.82] };
        cols[71] = TransientColumn { x: 71.0, top: 5.0, bottom: 79.0, amp: 0.86, bands: [0.18, 0.69, 0.50] };

        let lines = detect_transients(&cols);
        let [kick, snare, hats] = transient_colors();
        assert_eq!(lines.len(), 3, "loud mix must yield exactly 3 discrete drum lines: {lines:?}");
        assert_eq!((lines[0].column, lines[0].drum, lines[0].color), (20, 0, kick));
        assert_eq!((lines[1].column, lines[1].drum, lines[1].color), (45, 1, snare));
        assert_eq!((lines[2].column, lines[2].drum, lines[2].color), (70, 2, hats));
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

    #[test]
    fn wave_mipmap_handles_empty_tiny_and_odd_bin_counts() {
        assert_eq!(WaveMipmap::build(&[]).column_range(&[], 0, 0, 40.0), None);
        for len in [1usize, 2, 3, 5, 7, 17, 1023] {
            let bins: Vec<WaveBin> = (0..len)
                .map(|i| {
                    let t = (i as f32 + 1.0) / (len as f32 + 1.0);
                    bin(t * 0.9, t, 1.0 - t, 0.25)
                })
                .collect();
            let mip = WaveMipmap::build(&bins);
            for (a, b) in [(0, len), (0, 1), (len.saturating_sub(1), len), (1, len), (0, len + 5)] {
                let expected = column(&bins[a.min(len)..b.min(len)], 40.0);
                let actual = mip.column_range(&bins, a, b, 40.0);
                match (expected, actual) {
                    (None, None) => {}
                    (Some(e), Some(g)) => {
                        assert!((e.peak_l - g.peak_l).abs() < 1e-4, "len={len} {a}..{b}");
                        assert!((e.rms_l - g.rms_l).abs() < 1e-3, "len={len} {a}..{b}");
                        assert_eq!(e.colour, g.colour, "len={len} {a}..{b}");
                        assert_eq!(e.clipped, g.clipped, "len={len} {a}..{b}");
                    }
                    (e, g) => panic!("mismatch for len={len} {a}..{b}: {e:?} vs {g:?}"),
                }
            }
        }
    }

    #[test]
    fn wave_fingerprint_distinguishes_same_length_waveforms() {
        let a = vec![bin(0.2, 1.0, 0.0, 0.0); 128];
        let b = vec![bin(0.8, 0.0, 1.0, 0.0); 128];
        assert_ne!(wave_fingerprint(&a), wave_fingerprint(&b));
        assert_eq!(wave_fingerprint(&a), wave_fingerprint(&a));
    }

    #[test]
    fn points_fingerprint_distinguishes_length_kind_and_time_changes() {
        let a = [("circle", 1000.0, 0), ("slider", 2000.0, 1)];
        let b = [("circle", 1000.0, 0), ("circle", 2000.0, 1)];
        let c = [("circle", 1000.0, 0), ("slider", 2500.0, 1)];
        assert_eq!(points_fingerprint(&a), points_fingerprint(&a));
        assert_ne!(points_fingerprint(&a), points_fingerprint(&b));
        assert_ne!(points_fingerprint(&a), points_fingerprint(&c));
        assert_ne!(points_fingerprint(&a), points_fingerprint(&a[..1]));
    }

    #[test]
    fn simultaneous_low_and_high_attacks_share_the_exact_time() {
        let mut bins = vec![bin(0., 0., 0., 0.); 25];
        bins[10] = bin(0.95, 0.92, 0.10, 0.90);
        let hits = detect_bin_transients(&bins);
        assert_eq!(hits.iter().map(|t| (t.bin, t.drum)).collect::<Vec<_>>(), [(10, 0), (10, 2)]);
    }

    #[test]
    fn detect_bin_transients_classifies_snare_over_bass_as_snare_not_kick() {
        let mut bins = vec![bin(0.35, 0.30, 0.35, 0.15); 80];
        // Pure kick at bin 20: strong low jump, quiet mid/high.
        bins[20] = bin(0.92, 0.96, 0.25, 0.12);
        // Snare over bass at bin 45: low jumps slightly more than mid alone, while mid + high snap together.
        bins[45] = bin(0.90, 0.72, 0.68, 0.65);
        // Pure hat at bin 68: sharp high jump.
        bins[68] = bin(0.85, 0.18, 0.22, 0.98);
        let hits = detect_bin_transients(&bins);
        let [kick, snare, hats] = transient_colors();
        assert_eq!(hits.len(), 3, "expected 3 discrete drum transients: {hits:?}");
        assert_eq!((hits[0].bin, hits[0].drum, hits[0].color), (20, 0, kick));
        assert_eq!((hits[1].bin, hits[1].drum, hits[1].color), (45, 1, snare));
        assert_eq!((hits[2].bin, hits[2].drum, hits[2].color), (68, 2, hats));
    }
}
