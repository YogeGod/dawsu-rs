//! Offline VST3 audio-chain processor for the Sample Editor:
//! silence settle/flush, bounded latency compensation, +4 s tail capture (-60 dB trim + 3 ms fade),
//! per-slot wet/dry mix, and abort-on-first-timeout dry fallback.

use dawsu_audio::AudioClip;
use dawsu_audio_instruments::ShmChannel;
use dawsu_audio_instruments::host::{CTX_FLAG_PLAYING, CTX_FLAG_TEMPO_VALID, CTX_FLAG_TIME_SIG_VALID, ShmProcessContext};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const BLOCK_FRAMES: usize = 512;
const OFFLINE_TIMEOUT_MS: u32 = 500;
const MAX_SETTLE_SECS: f64 = 2.0;
const MIN_SETTLE_BLOCKS: usize = 2;
const SETTLE_SILENCE_LINEAR: f32 = 0.0001; // -80 dBFS
const MAX_TAIL_SECS: f64 = 4.0;
const TAIL_QUIET_SECS: f64 = 0.25;
const TAIL_SILENCE_LINEAR: f32 = 0.001; // -60 dBFS
const TAIL_FADE_MS: f64 = 3.0;

/// Abstract audio-block processor seam for Sample Editor VST3 inserts (backed by `ShmChannel` in
/// production and deterministic mocks in unit tests).
pub trait SampleFxProcessor: Send {
    fn latency_samples(&self) -> u32;
    fn take_restart_flags(&mut self) -> u32;
    fn set_timeout_override_ms(&mut self, timeout_ms: Option<u32>);
    #[allow(clippy::too_many_arguments)]
    fn process_audio_block(
        &mut self,
        sample_rate: f64,
        ctx: Option<&ShmProcessContext>,
        in_l: &[f32],
        in_r: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
        bypassed: bool,
    ) -> bool;
}

pub(crate) struct ShmSampleFxProcessor(pub(crate) ShmChannel);

impl SampleFxProcessor for ShmSampleFxProcessor {
    fn latency_samples(&self) -> u32 {
        self.0.latency_samples()
    }

    fn take_restart_flags(&mut self) -> u32 {
        self.0.take_restart_flags()
    }

    fn set_timeout_override_ms(&mut self, timeout_ms: Option<u32>) {
        self.0.set_timeout_override_ms(timeout_ms);
    }

    fn process_audio_block(
        &mut self,
        sample_rate: f64,
        ctx: Option<&ShmProcessContext>,
        in_l: &[f32],
        in_r: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
        bypassed: bool,
    ) -> bool {
        self.0.process_audio_block(sample_rate, ctx, &[], Some(in_l), Some(in_r), out_l, out_r, bypassed)
    }
}

#[derive(Clone)]
pub(crate) struct ActiveVstJobSlot {
    pub(crate) slot_id: String,
    pub(crate) name: String,
    pub(crate) wet_dry: f32,
    pub(crate) processor: Arc<Mutex<Box<dyn SampleFxProcessor>>>,
}

pub(crate) struct VstSlotRunReport {
    pub(crate) slot_id: String,
    pub(crate) error: Option<String>,
    pub(crate) latency_samples: u32,
}

/// Runs `clip` through the active Sample Editor VST3 chain offline with silence-settle/flush,
/// bounded latency compensation, up to +4 s reverb/delay tail capture (-60 dB trim + 3 ms tail fade),
/// per-slot wet/dry blend, and abort-on-first-timeout dry fallback.
pub(crate) fn process_clip_through_vst3_chain(clip: AudioClip, slots: &[ActiveVstJobSlot], cancel: &AtomicBool) -> Option<(AudioClip, Vec<VstSlotRunReport>)> {
    if slots.is_empty() {
        return Some((clip, Vec::new()));
    }
    let sr = clip.sample_rate.max(1);
    let in_ch = clip.channels.max(1);
    let in_frames = clip.samples.len() / in_ch;
    if in_frames == 0 {
        return Some((clip, Vec::new()));
    }

    // Upmix mono to stereo so stereo VST3 FX preserve stereo width and reverb tails.
    let mut cur_l = Vec::with_capacity(in_frames);
    let mut cur_r = Vec::with_capacity(in_frames);
    for f in 0..in_frames {
        let base = f * in_ch;
        let l = sanitize_f32(clip.samples[base]);
        let r = if in_ch >= 2 { sanitize_f32(clip.samples[base + 1]) } else { l };
        cur_l.push(l);
        cur_r.push(r);
    }

    let mut reports = Vec::with_capacity(slots.len());
    let zero_block = [0.0_f32; BLOCK_FRAMES];
    let mut out_l = [0.0_f32; BLOCK_FRAMES];
    let mut out_r = [0.0_f32; BLOCK_FRAMES];

    for slot in slots {
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        let mut proc = slot.processor.lock().unwrap_or_else(|e| e.into_inner());
        proc.set_timeout_override_ms(Some(OFFLINE_TIMEOUT_MS));

        let mut ctx = ShmProcessContext {
            state_flags: CTX_FLAG_PLAYING | CTX_FLAG_TEMPO_VALID | CTX_FLAG_TIME_SIG_VALID,
            sample_rate: f64::from(sr),
            tempo: 120.0,
            project_time_samples: 0,
            ..ShmProcessContext::default()
        };

        // 1. Silence settle/flush pass: drain residual reverb/delay tail and settle parameter smoothers.
        let max_settle_blocks = ((MAX_SETTLE_SECS * f64::from(sr)) / BLOCK_FRAMES as f64).ceil().max(MIN_SETTLE_BLOCKS as f64) as usize;
        let mut quiet_settle_blocks = 0usize;
        let mut aborted_err: Option<String> = None;
        for b in 0..max_settle_blocks {
            if cancel.load(Ordering::Acquire) {
                return None;
            }
            if !proc.process_audio_block(f64::from(sr), Some(&ctx), &zero_block, &zero_block, &mut out_l, &mut out_r, false) {
                aborted_err = Some(format!("{} timed out or stopped responding (using dry audio).", slot.name));
                break;
            }
            ctx.project_time_samples += BLOCK_FRAMES as i64;
            if block_peak(&out_l, &out_r) < SETTLE_SILENCE_LINEAR {
                quiet_settle_blocks += 1;
            } else {
                quiet_settle_blocks = 0;
            }
            if b + 1 >= MIN_SETTLE_BLOCKS && quiet_settle_blocks >= 2 {
                break;
            }
        }

        if let Some(err) = aborted_err {
            reports.push(VstSlotRunReport { slot_id: slot.slot_id.clone(), error: Some(err), latency_samples: 0 });
            continue;
        }

        // 2. Clamp plugin latency to 2.0 s to guard against buggy third-party plugins.
        let raw_latency = proc.latency_samples();
        let latency = (raw_latency as usize).min((sr as usize).saturating_mul(2));
        let src_frames = cur_l.len();
        let mandatory_frames = src_frames.saturating_add(latency);
        let max_tail_frames = (MAX_TAIL_SECS * f64::from(sr)).round() as usize;
        let quiet_target_frames = (TAIL_QUIET_SECS * f64::from(sr)).round().max(1.0) as usize;

        let mut wet_l = Vec::with_capacity(mandatory_frames + BLOCK_FRAMES * 4);
        let mut wet_r = Vec::with_capacity(mandatory_frames + BLOCK_FRAMES * 4);
        let mut in_l_buf = [0.0_f32; BLOCK_FRAMES];
        let mut in_r_buf = [0.0_f32; BLOCK_FRAMES];

        // 3. Feed `src_frames + latency` frames unconditionally before starting tail silence detection.
        let mut pos = 0usize;
        while pos < mandatory_frames {
            if cancel.load(Ordering::Acquire) {
                return None;
            }
            let n = (mandatory_frames - pos).min(BLOCK_FRAMES);
            for i in 0..n {
                let idx = pos + i;
                if idx < src_frames {
                    in_l_buf[i] = cur_l[idx];
                    in_r_buf[i] = cur_r[idx];
                } else {
                    in_l_buf[i] = 0.0;
                    in_r_buf[i] = 0.0;
                }
            }
            if !proc.process_audio_block(f64::from(sr), Some(&ctx), &in_l_buf[..n], &in_r_buf[..n], &mut out_l[..n], &mut out_r[..n], false) {
                aborted_err = Some(format!("{} timed out or stopped responding (using dry audio).", slot.name));
                break;
            }
            ctx.project_time_samples += n as i64;
            wet_l.extend(out_l[..n].iter().copied().map(sanitize_f32));
            wet_r.extend(out_r[..n].iter().copied().map(sanitize_f32));
            pos += n;
        }

        if let Some(err) = aborted_err {
            reports.push(VstSlotRunReport { slot_id: slot.slot_id.clone(), error: Some(err), latency_samples: raw_latency });
            continue;
        }

        // 4. Capture reverb/delay tail up to MAX_TAIL_SECS, stopping early after 0.25 s < -60 dBFS.
        let mut tail_fed = 0usize;
        let mut quiet_run = 0usize;
        while tail_fed < max_tail_frames && quiet_run < quiet_target_frames {
            if cancel.load(Ordering::Acquire) {
                return None;
            }
            let n = (max_tail_frames - tail_fed).min(BLOCK_FRAMES);
            if !proc.process_audio_block(f64::from(sr), Some(&ctx), &zero_block[..n], &zero_block[..n], &mut out_l[..n], &mut out_r[..n], false) {
                aborted_err = Some(format!("{} timed out during tail capture (using dry audio).", slot.name));
                break;
            }
            ctx.project_time_samples += n as i64;
            for i in 0..n {
                let l = sanitize_f32(out_l[i]);
                let r = sanitize_f32(out_r[i]);
                wet_l.push(l);
                wet_r.push(r);
                if l.abs().max(r.abs()) < TAIL_SILENCE_LINEAR {
                    quiet_run += 1;
                } else {
                    quiet_run = 0;
                }
            }
            tail_fed += n;
        }

        if let Some(err) = aborted_err {
            reports.push(VstSlotRunReport { slot_id: slot.slot_id.clone(), error: Some(err), latency_samples: raw_latency });
            continue;
        }

        // 5. Discard initial `latency` wet frames, blend Wet/Dry, and trim trailing silence beyond `src_frames`.
        let aligned_l = if latency < wet_l.len() { &wet_l[latency..] } else { &[] };
        let aligned_r = if latency < wet_r.len() { &wet_r[latency..] } else { &[] };
        let total_out = src_frames.max(aligned_l.len());
        let wet_mix = slot.wet_dry.clamp(0.0, 1.0);
        let dry_mix = 1.0 - wet_mix;

        let mut next_l = Vec::with_capacity(total_out);
        let mut next_r = Vec::with_capacity(total_out);
        for i in 0..total_out {
            let dl = if i < src_frames { cur_l[i] } else { 0.0 };
            let dr = if i < src_frames { cur_r[i] } else { 0.0 };
            let wl = if i < aligned_l.len() { aligned_l[i] } else { 0.0 };
            let wr = if i < aligned_r.len() { aligned_r[i] } else { 0.0 };
            next_l.push(sanitize_f32(dl * dry_mix + wl * wet_mix));
            next_r.push(sanitize_f32(dr * dry_mix + wr * wet_mix));
        }

        // Trim silent tail back to at least `src_frames`, applying a 3 ms micro-fade if trimmed.
        let mut keep = next_l.len();
        while keep > src_frames && next_l[keep - 1].abs().max(next_r[keep - 1].abs()) < TAIL_SILENCE_LINEAR {
            keep -= 1;
        }
        let trimmed = keep < next_l.len() && keep > src_frames;
        next_l.truncate(keep);
        next_r.truncate(keep);
        if trimmed {
            let fade_frames = ((TAIL_FADE_MS * f64::from(sr)) / 1000.0).round() as usize;
            let fade_frames = fade_frames.min(keep.saturating_sub(src_frames)).min(keep);
            if fade_frames >= 2 {
                let start = keep - fade_frames;
                let denom = (fade_frames - 1) as f64;
                for i in 0..fade_frames {
                    let frac = i as f64 / denom;
                    let gain = (0.5 * (1.0 + (std::f64::consts::PI * frac).cos())) as f32;
                    next_l[start + i] *= gain;
                    next_r[start + i] *= gain;
                }
            }
        }

        cur_l = next_l;
        cur_r = next_r;
        reports.push(VstSlotRunReport { slot_id: slot.slot_id.clone(), error: None, latency_samples: raw_latency });
    }

    let mut interleaved = Vec::with_capacity(cur_l.len() * 2);
    for i in 0..cur_l.len() {
        interleaved.push(cur_l[i]);
        interleaved.push(cur_r[i]);
    }
    Some((AudioClip { samples: interleaved, channels: 2, sample_rate: sr }, reports))
}

fn block_peak(l: &[f32], r: &[f32]) -> f32 {
    let mut peak = 0.0_f32;
    for (&a, &b) in l.iter().zip(r.iter()) {
        peak = peak.max(sanitize_f32(a).abs()).max(sanitize_f32(b).abs());
    }
    peak
}

#[inline]
fn sanitize_f32(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}
