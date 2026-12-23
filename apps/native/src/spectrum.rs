//! The Mixer's spectrum panel (MAP.md W5-1, Tauri `SpectrumPanel.svelte` and `lib/spectrum.js`):
//! the master output's spectrum on a log frequency axis with a calibrated tilt, octave marks, a
//! scrolling magma waterfall, and the strongest pitch. The analysis is the backend's
//! `SpectrumAnalyzer` fed from the audio engine's tap, as Tauri's scene thread feeds it.

use dawsu_application::Application;
use dawsu_application::spectrum::{SPECTRUM_BINS, SpectrumAnalyzer, SpectrumFrame};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke};

pub const MIN_HZ: f64 = 20.0;
pub const MAX_HZ: f64 = 20000.0;
const NOTE_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

/// `binToFreq`: a bin's frequency, 20 Hz to 20 kHz on a log scale.
pub fn bin_to_freq(index: usize, count: usize) -> f64 {
    let t = (index as f64 / (count.max(2) - 1) as f64).clamp(0.0, 1.0);
    MIN_HZ * (MAX_HZ / MIN_HZ).powf(t)
}

/// `freqToX`.
pub fn freq_to_x(hz: f64, width: f64) -> f64 {
    // JS `!(hz > 0 && width > 0)`: a NaN also returns 0.
    if hz.is_nan() || width.is_nan() || hz <= 0.0 || width <= 0.0 {
        return 0.0;
    }
    (hz.clamp(MIN_HZ, MAX_HZ) / MIN_HZ).log2() / (MAX_HZ / MIN_HZ).log2() * width
}

/// `xToFreq`.
pub fn x_to_freq(x: f64, width: f64) -> f64 {
    if width.is_nan() || width <= 0.0 {
        return MIN_HZ;
    }
    MIN_HZ * (MAX_HZ / MIN_HZ).powf((x / width).clamp(0.0, 1.0))
}

/// `applyTilt`: dB per octave around 1 kHz.
pub fn apply_tilt(db: f64, hz: f64, tilt: f64) -> f64 {
    if !db.is_finite() || hz.is_nan() || hz <= 0.0 || tilt == 0.0 {
        return db;
    }
    db + tilt * (hz / 1000.0).log2()
}

/// `freqToNote`: the nearest note's name, MIDI number and cents off, within 16 Hz to 22 kHz.
pub fn freq_to_note(hz: f64) -> Option<(String, i32, i32)> {
    if !hz.is_finite() || !(16.0..=22000.0).contains(&hz) {
        return None;
    }
    let midi_f = 69.0 + 12.0 * (hz / 440.0).log2();
    let midi = (midi_f + 0.5).floor() as i32;
    if !(0..=127).contains(&midi) {
        return None;
    }
    let cents = ((midi_f - f64::from(midi)) * 100.0 + 0.5).floor() as i32;
    Some((format!("{}{}", NOTE_NAMES[midi.rem_euclid(12) as usize], midi.div_euclid(12) - 1), midi, cents))
}

const MAGMA: [(f64, [f64; 3]); 6] = [
    (0.0, [10.0, 8.0, 18.0]),
    (0.25, [59.0, 15.0, 112.0]),
    (0.5, [140.0, 41.0, 129.0]),
    (0.72, [222.0, 73.0, 104.0]),
    (0.88, [254.0, 159.0, 109.0]),
    (1.0, [252.0, 253.0, 191.0]),
];

/// `magmaRgb`.
pub fn magma_rgb(norm: f64) -> [u8; 3] {
    let t = if norm.is_finite() { norm.clamp(0.0, 1.0) } else { 0.0 };
    let mut hi = 1;
    while hi < MAGMA.len() - 1 && t > MAGMA[hi].0 {
        hi += 1;
    }
    let ((t0, c0), (t1, c1)) = (MAGMA[hi - 1], MAGMA[hi]);
    let f = if t1 > t0 { (t - t0) / (t1 - t0) } else { 0.0 };
    [0, 1, 2].map(|i| (c0[i] + (c1[i] - c0[i]) * f + 0.5).floor() as u8)
}

const WATERFALL_W: usize = 320;
const WATERFALL_H: usize = 72;

/// The panel's state: on or off, the analyser and its last frame, the tilt, the waterfall.
pub struct Spectrum {
    pub open: bool,
    analyzer: SpectrumAnalyzer,
    buffer: Vec<f32>,
    frame: SpectrumFrame,
    tilt: f64,
    waterfall: Option<egui::TextureHandle>,
    pixels: Vec<Color32>,
    /// Where the plot sat last frame: the readout above it shows the hovered frequency.
    last_plot: Option<Rect>,
}

impl Default for Spectrum {
    fn default() -> Self {
        Spectrum {
            open: false,
            analyzer: SpectrumAnalyzer::new(),
            buffer: Vec::new(),
            frame: SpectrumFrame::default(),
            tilt: 4.5,
            waterfall: None,
            pixels: vec![Color32::from_rgb(10, 8, 18); WATERFALL_W * WATERFALL_H],
            last_plot: None,
        }
    }
}

impl Spectrum {
    /// The Spectrum button: the audio engine taps the output only while the panel is open.
    pub fn toggle(&mut self, app: &mut Application) {
        self.open = !self.open;
        app.set_spectrum_tap_enabled(self.open);
        self.analyzer.reset();
        self.frame = SpectrumFrame::default();
    }

    /// Reads the samples the tap gathered since the last frame (Tauri's scene thread does this).
    fn update(&mut self, app: &Application) -> bool {
        let Some(tap) = app.spectrum_tap() else { return false };
        // `drain_into` appends, so the buffer starts empty each time (as Tauri's `tap_buf.clear()`).
        self.buffer.clear();
        let (count, rate) = tap.drain_into(&mut self.buffer, 8192);
        if count == 0 {
            return false;
        }
        if let Some(frame) = self.analyzer.push_samples(&self.buffer[..count], rate) {
            self.frame = frame;
            return true;
        }
        false
    }

    pub fn show(&mut self, ui: &mut egui::Ui, app: &Application) {
        // Repaints are paced by `repaint::repaint_policy` (16 ms while the spectrum is open).
        let fresh = self.update(app);
        let bins: Vec<f64> = self.frame.bins_db.iter().map(|&d| f64::from(d)).collect();
        let readout = match (self.frame.midi_note, self.frame.peak_hz > 0.0) {
            (Some(_), true) => match freq_to_note(f64::from(self.frame.peak_hz)) {
                Some((name, _, _)) => format!("{name} · {:.1} Hz ({}{}c)", self.frame.peak_hz, if self.frame.cents >= 0 { "+" } else { "" }, self.frame.cents),
                None => format!("{:.1} Hz", self.frame.peak_hz),
            },
            _ => "No clear pitch".into(),
        };
        // As wide as the panel gives (the Mixer shrinks it so the Master card stays in view).
        let width = ui.available_width().clamp(40.0, 320.0).floor();
        // The readout and tilt row sit above the plot (wrapping when narrow); the plot takes the
        // height left, so nothing falls out of the panel. The hover readout uses last frame's plot.
        let hover = ui.ctx().pointer_hover_pos().and_then(|p| self.last_plot.filter(|r| r.contains(p)).map(|r| f64::from(p.x - r.left())));
        ui.horizontal_wrapped(|ui| {
            let text = match hover {
                Some(x) => {
                    let hz = x_to_freq(x, f64::from(width));
                    let index = ((hz / MIN_HZ).log2() / (MAX_HZ / MIN_HZ).log2() * (SPECTRUM_BINS - 1) as f64).round() as usize;
                    let db = apply_tilt(bins[index.min(SPECTRUM_BINS - 1)], hz, self.tilt);
                    let note = freq_to_note(hz).map_or(String::new(), |n| format!("{} · ", n.0));
                    format!("{note}{} Hz · {db:.1} dB", hz.round())
                }
                None => readout,
            };
            ui.label(RichText::new(text).small());
            for value in [0.0, 3.0, 4.5] {
                let label = if value == 0.0 { "Flat".to_string() } else { format!("+{value}") };
                if ui
                    .add(egui::Button::selectable(self.tilt == value, RichText::new(label).small()))
                    .on_hover_text("Spectral tilt, dB per octave around 1 kHz")
                    .clicked()
                {
                    self.tilt = value;
                }
            }
        });
        let height = ui.available_height().clamp(60.0, 190.0).floor();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
        self.last_plot = Some(rect);
        let painter = ui.painter_at(rect);
        let plot_h = (rect.height() * 0.56).floor();
        let ruler_h = 16.0;
        let plot = Rect::from_min_size(rect.min, egui::vec2(width, plot_h));
        let back = Color32::from_rgb(0x0e, 0x0e, 0x11);
        let line = crate::theme::palette().accent_text_on(back);
        painter.rect_filled(plot, 0.0, back);
        let y_of = |db: f64| plot.top() + ((1.0 - ((db + 90.0) / 90.0).clamp(0.0, 1.0)) * f64::from(plot_h - 6.0) + 3.0) as f32;
        for db in [-12.0, -24.0, -48.0, -72.0] {
            painter.hline(plot.x_range(), y_of(db) + 0.5, Stroke::new(1.0, Color32::from_white_alpha(18)));
        }
        let points: Vec<Pos2> = (0..SPECTRUM_BINS)
            .map(|i| {
                let hz = bin_to_freq(i, SPECTRUM_BINS);
                Pos2::new(plot.left() + freq_to_x(hz, f64::from(width)) as f32, y_of(apply_tilt(bins[i], hz, self.tilt)))
            })
            .collect();
        for pair in points.windows(2) {
            let mesh = [pair[0], pair[1], Pos2::new(pair[1].x, plot.bottom()), Pos2::new(pair[0].x, plot.bottom())];
            painter.add(egui::Shape::convex_polygon(mesh.to_vec(), line.gamma_multiply(0.16), Stroke::NONE));
        }
        painter.add(egui::Shape::line(points, Stroke::new(1.4, line)));
        // The octave ruler: C1 to C8.
        let ruler = Rect::from_min_size(Pos2::new(rect.left(), plot.bottom()), egui::vec2(width, ruler_h));
        painter.rect_filled(ruler, 0.0, Color32::from_rgb(0x14, 0x14, 0x18));
        for (hz, label) in [(32.7, "C1"), (65.4, "C2"), (130.8, "C3"), (261.6, "C4"), (523.3, "C5"), (1046.5, "C6"), (2093.0, "C7"), (4186.0, "C8")] {
            let x = rect.left() + freq_to_x(hz, f64::from(width)) as f32;
            painter.vline(x, plot.top()..=ruler.bottom(), Stroke::new(1.0, Color32::from_white_alpha(14)));
            painter.text(
                Pos2::new((x + 2.0).min(rect.right() - 18.0), ruler.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(9.0),
                Color32::from_gray(0x8e),
            );
        }
        // The waterfall: each new frame pushes the rows down and paints the newest on top.
        if fresh {
            self.pixels.copy_within(0..WATERFALL_W * (WATERFALL_H - 1), WATERFALL_W);
            for x in 0..WATERFALL_W {
                let hz = x_to_freq(x as f64, WATERFALL_W as f64);
                let t = x as f64 / (WATERFALL_W - 1) as f64 * (SPECTRUM_BINS - 1) as f64;
                let b0 = t.floor() as usize;
                let b1 = (b0 + 1).min(SPECTRUM_BINS - 1);
                let raw = bins[b0] * (1.0 - (t - b0 as f64)) + bins[b1] * (t - b0 as f64);
                let [r, g, b] = magma_rgb((apply_tilt(raw, hz, self.tilt) + 90.0) / 86.0);
                self.pixels[x] = Color32::from_rgb(r, g, b);
            }
        }
        // Build the image only when there is something new to upload (no 92 kB copy per frame).
        if fresh || self.waterfall.is_none() {
            let image = egui::ColorImage::new([WATERFALL_W, WATERFALL_H], self.pixels.clone());
            match &mut self.waterfall {
                Some(texture) => texture.set(image, egui::TextureOptions::NEAREST),
                None => self.waterfall = Some(ui.ctx().load_texture("spectrum-waterfall", image, egui::TextureOptions::NEAREST)),
            }
        }
        if let Some(texture) = &self.waterfall {
            let fall = Rect::from_min_max(Pos2::new(rect.left(), ruler.bottom()), rect.max);
            painter.image(texture.id(), fall, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        if let Some(x) = hover {
            painter.vline(rect.left() + x as f32 + 0.5, rect.y_range(), Stroke::new(1.0, Color32::from_white_alpha(90)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tauri's spectrum cases.
    #[test]
    fn the_spectrum_helpers_read_as_tauri_s() {
        assert_eq!(freq_to_note(440.0), Some(("A4".into(), 69, 0)));
        assert_eq!(freq_to_note(261.6256).map(|n| n.0), Some("C4".into()));
        assert_eq!(apply_tilt(-20.0, 1000.0, 4.5), -20.0);
        assert!((apply_tilt(-20.0, 2000.0, 4.5) + 15.5).abs() < 1e-6);
        assert!((apply_tilt(-20.0, 500.0, 4.5) + 24.5).abs() < 1e-6);
        assert!(bin_to_freq(0, SPECTRUM_BINS) >= 19.9 && bin_to_freq(SPECTRUM_BINS - 1, SPECTRUM_BINS) <= 20001.0);
        assert_eq!(magma_rgb(0.0), [10, 8, 18]);
        assert_eq!(magma_rgb(1.0), [252, 253, 191]);
        assert!((freq_to_x(x_to_freq(123.0, 320.0), 320.0) - 123.0).abs() < 1e-9);
        assert_eq!(freq_to_note(10.0), None);
    }
}
