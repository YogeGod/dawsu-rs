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
