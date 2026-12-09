//! Zoomable min/max waveform summary builder for the Sample Editor canvas.

use dawsu_audio::AudioClip;

/// Pre-computed min/max waveform columns for rendering without touching raw PCM on the UI thread.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WaveformSummary {
    /// `(min, max)` sample envelope per horizontal column, in `[-1.0, 1.0]`.
    pub columns: Vec<(f32, f32)>,
    pub frames: usize,
    pub sample_rate: u32,
    pub channels: usize,
}

impl WaveformSummary {
    pub fn duration_ms(&self) -> f64 {
        self.frames as f64 * 1000.0 / self.sample_rate.max(1) as f64
    }
}

/// Builds a min/max waveform summary over `[view_start_frac, view_end_frac]` into `num_columns` bins.
pub fn build_waveform_summary(clip: &AudioClip, view_start_frac: f32, view_end_frac: f32, num_columns: usize) -> WaveformSummary {
    let channels = clip.channels.max(1);
    let total_frames = clip.samples.len() / channels;
    if total_frames == 0 || num_columns == 0 {
        return WaveformSummary { columns: Vec::new(), frames: total_frames, sample_rate: clip.sample_rate, channels };
    }

    let start_frac = view_start_frac.clamp(0.0, 1.0);
    let end_frac = view_end_frac.clamp(start_frac, 1.0);
    let span_frac = (end_frac - start_frac).max(1e-6);

    let mut columns = Vec::with_capacity(num_columns);
    for col in 0..num_columns {
        let f0 = ((start_frac + span_frac * (col as f32 / num_columns as f32)) * total_frames as f32).floor() as usize;
        let f1 = ((start_frac + span_frac * ((col + 1) as f32 / num_columns as f32)) * total_frames as f32).ceil() as usize;
        let lo = f0.min(total_frames.saturating_sub(1));
        let hi = f1.max(lo + 1).min(total_frames);

        let mut min_v = 0.0_f32;
        let mut max_v = 0.0_f32;
        let mut initialized = false;
        for f in lo..hi {
            let base = f * channels;
            for c in 0..channels {
                let s = clip.samples[base + c];
                if !s.is_finite() {
                    continue;
                }
                if !initialized {
                    min_v = s;
                    max_v = s;
                    initialized = true;
                } else {
                    min_v = min_v.min(s);
                    max_v = max_v.max(s);
                }
            }
        }
        columns.push((min_v.clamp(-1.0, 1.0), max_v.clamp(-1.0, 1.0)));
    }

    WaveformSummary { columns, frames: total_frames, sample_rate: clip.sample_rate, channels }
}
