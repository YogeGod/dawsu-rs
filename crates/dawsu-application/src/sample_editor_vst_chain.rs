//! Offline VST3 audio-chain processor for the Sample Editor and the Mixer's "Write into sounds…":
//! silence settle/flush, bounded latency compensation, +4 s tail capture (-60 dB trim + 3 ms fade),
//! per-slot wet/dry mix, and abort-on-first-timeout dry fallback. An effect that restarts itself
//! plays nothing until it is back, so a render waits for it and starts the sound again.

use dawsu_audio::AudioClip;
use dawsu_audio_instruments::ShmChannel;
use dawsu_audio_instruments::host::{CTX_FLAG_PLAYING, CTX_FLAG_TEMPO_VALID, CTX_FLAG_TIME_SIG_VALID, ShmProcessContext};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const BLOCK_FRAMES: usize = 512;
const OFFLINE_TIMEOUT_MS: u32 = 500;
const MAX_SETTLE_SECS: f64 = 2.0;
const SETTLE_QUIET_BLOCKS: usize = 2;
const SETTLE_SILENCE_LINEAR: f32 = 0.0001; // -80 dBFS
const MAX_TAIL_SECS: f64 = 4.0;
/// How long after a sound an echo can come.
const TAIL_QUIET_SECS: f64 = 1.0;
const TAIL_SILENCE_LINEAR: f32 = 0.001; // -60 dBFS
const TAIL_FADE_MS: f64 = 3.0;
/// Quieter than this is silence (-90 dBFS).
pub(crate) const SILENT: f32 = 3.2e-5;
/// How long a sound waits for an effect, from the first time on that it restarts itself.
const MAX_RESTART: Duration = Duration::from_millis(if cfg!(test) { 1_500 } else { 5_000 });
/// How long an effect plays silence after it was loaded or restarted itself. Some load a part in
/// the background, like the cabinet of a guitar amp, and do not say when they are done.
pub(crate) const WARM_UP: Duration = Duration::from_millis(if cfg!(test) { 50 } else { 500 });

/// Abstract audio-block processor seam for Sample Editor VST3 inserts (backed by `ShmChannel` in
/// production and deterministic mocks in unit tests).
pub trait SampleFxProcessor: Send {
    fn latency_samples(&self) -> u32;
    fn take_restart_flags(&mut self) -> u32;
    /// Whether the last block was not played because the effect was restarting itself.
    fn is_restarting(&self) -> bool {
        false
    }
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

    fn is_restarting(&self) -> bool {
        self.0.is_restarting()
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
    /// It got a sound and gave back silence: it loaded wrong, or its settings do that.
    pub(crate) silent: bool,
    pub(crate) latency_samples: u32,
}

/// Why an effect did not play a sound to its end.
enum NotPlayed {
    Cancelled,
    /// It restarted itself, so blocks are missing or late.
    Restarted,
    Failed(String),
}

/// What an effect made of a sound: from the first block on, so it starts `latency` frames late.
struct Wet {
    l: Vec<f32>,
    r: Vec<f32>,
    latency: usize,
}

/// An effect that plays a sound block by block.
struct Player<'a> {
    effect: &'a mut dyn SampleFxProcessor,
    name: &'a str,
    ctx: ShmProcessContext,
    cancel: &'a AtomicBool,
    /// When it restarted itself in this sound, the first and the last time.
    restarts: Option<(Instant, Instant)>,
    out_l: [f32; BLOCK_FRAMES],
    out_r: [f32; BLOCK_FRAMES],
}

impl Player<'_> {
    /// Plays one block into `out_l` and `out_r`.
    fn block(&mut self, in_l: &[f32], in_r: &[f32]) -> Result<(), NotPlayed> {
        if self.cancel.load(Ordering::Acquire) {
            return Err(NotPlayed::Cancelled);
        }
        let n = in_l.len();
        if self.effect.process_audio_block(self.ctx.sample_rate, Some(&self.ctx), in_l, in_r, &mut self.out_l[..n], &mut self.out_r[..n], false) {
            self.ctx.project_time_samples += n as i64;
            return Ok(());
        }
        Err(if self.effect.is_restarting() {
            self.restarted()
        } else {
            NotPlayed::Failed(format!("{} timed out or stopped responding (using dry audio).", self.name))
        })
    }

    /// Notes that the effect restarted itself, and says whether the sound still waits for it.
    fn restarted(&mut self) -> NotPlayed {
        let now = Instant::now();
        let first = self.restarts.map_or(now, |(first, _)| first);
        self.restarts = Some((first, now));
        if now - first < MAX_RESTART {
            return NotPlayed::Restarted;
        }
        NotPlayed::Failed(format!("{} restarted itself and was not ready again (using dry audio).", self.name))
    }

    /// Plays silence until the effect is quiet: drains the tail of the sound before and settles
    /// parameter smoothers. Waits for an effect that is restarting itself, and gives it the time to
    /// get ready again.
    fn settle(&mut self) -> Result<(), NotPlayed> {
        let max_blocks = ((MAX_SETTLE_SECS * self.ctx.sample_rate) / BLOCK_FRAMES as f64).ceil() as usize;
        let (mut blocks, mut quiet) = (0, 0);
        while (blocks < max_blocks && quiet < SETTLE_QUIET_BLOCKS) || self.restarts.is_some_and(|(_, last)| last.elapsed() < WARM_UP) {
            match self.block(&[0.0; BLOCK_FRAMES], &[0.0; BLOCK_FRAMES]) {
                Err(NotPlayed::Restarted) => quiet = 0,
                Err(why) => return Err(why),
                Ok(()) => {
                    blocks += 1;
                    quiet = if block_peak(&self.out_l, &self.out_r) < SETTLE_SILENCE_LINEAR { quiet + 1 } else { 0 };
                }
            }
            if self.restarts.is_some() {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        Ok(())
    }
}

/// Plays the sound `l` and `r`, from a quiet start to the end of its tail.
fn play(player: &mut Player<'_>, sr: u32, l: &[f32], r: &[f32]) -> Result<Wet, NotPlayed> {
    player.ctx.project_time_samples = 0;
    // 1. Silence settle/flush pass.
    player.settle()?;

    // 2. Clamp plugin latency to 2.0 s to guard against buggy third-party plugins.
    let raw_latency = player.effect.latency_samples();
    let latency = (raw_latency as usize).min((sr as usize).saturating_mul(2));
    let src_frames = l.len();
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
        let n = (mandatory_frames - pos).min(BLOCK_FRAMES);
        for i in 0..n {
            let idx = pos + i;
            if idx < src_frames {
                in_l_buf[i] = l[idx];
                in_r_buf[i] = r[idx];
            } else {
                in_l_buf[i] = 0.0;
                in_r_buf[i] = 0.0;
            }
        }
        player.block(&in_l_buf[..n], &in_r_buf[..n])?;
        wet_l.extend(player.out_l[..n].iter().copied().map(sanitize_f32));
        wet_r.extend(player.out_r[..n].iter().copied().map(sanitize_f32));
        pos += n;
    }

    // 4. Capture reverb/delay tail up to MAX_TAIL_SECS, stopping early after TAIL_QUIET_SECS < -60 dBFS.
    let mut tail_fed = 0usize;
    let mut quiet_run = 0usize;
    while tail_fed < max_tail_frames && quiet_run < quiet_target_frames {
        let n = (max_tail_frames - tail_fed).min(BLOCK_FRAMES);
        player.block(&[0.0; BLOCK_FRAMES][..n], &[0.0; BLOCK_FRAMES][..n])?;
        for i in 0..n {
            let l = sanitize_f32(player.out_l[i]);
            let r = sanitize_f32(player.out_r[i]);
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
    // With another delay than at the start, the sound would be early or late.
    if player.effect.latency_samples() != raw_latency {
        return Err(player.restarted());
    }
    Ok(Wet { l: wet_l, r: wet_r, latency })
}

/// Gives effects that were just loaded, or got other settings, the time to get ready. `None` once
/// `cancel` is set: they may not be ready then.
pub(crate) fn warm_up(slots: &[ActiveVstJobSlot], sample_rate: u32, cancel: &AtomicBool) -> Option<()> {
    let silence = [0.0_f32; BLOCK_FRAMES];
    let (mut out_l, mut out_r) = (silence, silence);
    let ctx = ShmProcessContext { sample_rate: f64::from(sample_rate), ..ShmProcessContext::default() };
    let began = Instant::now();
    let mut ready_since = began;
    while !slots.is_empty() && ready_since.elapsed() < WARM_UP && began.elapsed() < MAX_RESTART {
        if cancel.load(Ordering::Acquire) {
            return None;
        }
        for slot in slots {
            let mut effect = slot.processor.lock().unwrap_or_else(|e| e.into_inner());
            effect.set_timeout_override_ms(Some(OFFLINE_TIMEOUT_MS));
            if !effect.process_audio_block(ctx.sample_rate, Some(&ctx), &silence, &silence, &mut out_l, &mut out_r, false) && effect.is_restarting() {
                ready_since = Instant::now();
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Some(())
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
    for slot in slots {
        let mut effect = slot.processor.lock().unwrap_or_else(|e| e.into_inner());
        effect.set_timeout_override_ms(Some(OFFLINE_TIMEOUT_MS));
        let ctx = ShmProcessContext {
            state_flags: CTX_FLAG_PLAYING | CTX_FLAG_TEMPO_VALID | CTX_FLAG_TIME_SIG_VALID,
            sample_rate: f64::from(sr),
            tempo: 120.0,
            ..ShmProcessContext::default()
        };
        let silence = [0.0; BLOCK_FRAMES];
        let mut player = Player { effect: effect.as_mut(), name: &slot.name, ctx, cancel, restarts: None, out_l: silence, out_r: silence };
        let played = loop {
            match play(&mut player, sr, &cur_l, &cur_r) {
                Err(NotPlayed::Restarted) => {}
                played => break played,
            }
        };
        let raw_latency = effect.latency_samples();
        let Wet { l: wet_l, r: wet_r, latency } = match played {
            Ok(wet) => wet,
            Err(NotPlayed::Failed(error)) => {
                reports.push(VstSlotRunReport { slot_id: slot.slot_id.clone(), error: Some(error), silent: false, latency_samples: raw_latency });
                continue;
            }
            Err(NotPlayed::Cancelled | NotPlayed::Restarted) => return None,
        };
        let src_frames = cur_l.len();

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

        let is_silent = |l: &[f32], r: &[f32]| block_peak(l, r) < SILENT;
        let silent = wet_mix > 0.0 && !is_silent(&cur_l, &cur_r) && (is_silent(aligned_l, aligned_r) || is_silent(&next_l, &next_r));
        cur_l = next_l;
        cur_r = next_r;
        reports.push(VstSlotRunReport { slot_id: slot.slot_id.clone(), error: None, silent, latency_samples: raw_latency });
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// Restarts itself when it gets one of these blocks. It then plays nothing for `away`, and
    /// comes back with 100 samples more delay and nothing in it. After that it is silent for the
    /// time it `loads`, and does not say so.
    #[derive(Default)]
    struct Restarting {
        blocks: Vec<usize>,
        away: Duration,
        loads: Duration,
        /// How long its fourth block takes.
        slow: Duration,
        block: usize,
        back_at: Option<Instant>,
        loaded_at: Option<Instant>,
        delay: VecDeque<f32>,
    }

    impl SampleFxProcessor for Restarting {
        fn latency_samples(&self) -> u32 {
            self.delay.len() as u32
        }
        fn take_restart_flags(&mut self) -> u32 {
            0
        }
        fn is_restarting(&self) -> bool {
            self.back_at.is_some()
        }
        fn set_timeout_override_ms(&mut self, _: Option<u32>) {}
        fn process_audio_block(
            &mut self,
            _: f64,
            _: Option<&ShmProcessContext>,
            in_l: &[f32],
            _: &[f32],
            out_l: &mut [f32],
            out_r: &mut [f32],
            _: bool,
        ) -> bool {
            if self.back_at.is_none() {
                self.block += 1;
                if self.block == 4 {
                    std::thread::sleep(self.slow);
                }
                self.back_at = self.blocks.contains(&self.block).then(|| Instant::now() + self.away);
            }
            if let Some(back_at) = self.back_at {
                if Instant::now() < back_at {
                    out_l.fill(0.0);
                    out_r.fill(0.0);
                    return false;
                }
                self.back_at = None;
                self.loaded_at = Some(Instant::now() + self.loads);
                self.delay = VecDeque::from(vec![0.0; self.delay.len() + 100]);
            }
            let volume = if self.loaded_at.is_some_and(|at| Instant::now() < at) { 0.0 } else { 1.0 };
            for ((l, r), input) in out_l.iter_mut().zip(out_r).zip(in_l) {
                self.delay.push_back(*input * volume);
                *l = self.delay.pop_front().unwrap();
                *r = *l;
            }
            true
        }
    }

    fn sound() -> AudioClip {
        AudioClip { samples: (0..3000).map(|i| 0.8 - i as f32 / 5000.0).collect(), channels: 1, sample_rate: 44_100 }
    }

    /// The left side of the sound after an effect that restarts itself, and what went wrong.
    fn run(effect: Restarting) -> (Vec<f32>, Option<String>) {
        let slot = ActiveVstJobSlot { slot_id: "fx".into(), name: "Drive".into(), wet_dry: 1.0, processor: Arc::new(Mutex::new(Box::new(effect))) };
        let (clip, mut reports) = process_clip_through_vst3_chain(sound(), &[slot], &AtomicBool::new(false)).unwrap();
        (clip.samples.iter().step_by(2).copied().collect(), reports.remove(0).error)
    }

    #[test]
    fn a_sound_stays_whole_when_the_effect_restarts_itself() {
        let away = Duration::from_millis(20);
        let effects = [
            // With the first block, as after it got its settings. In the sound, once and twice.
            Restarting { blocks: vec![1], away, ..Default::default() },
            Restarting { blocks: vec![2], away, ..Default::default() },
            Restarting { blocks: vec![5], away, ..Default::default() },
            Restarting { blocks: vec![5, 30], away, ..Default::default() },
            // Back at once, so that only its delay changes, and then it loads a part.
            Restarting { blocks: vec![5], loads: WARM_UP / 2, ..Default::default() },
            // Late in a sound that takes long.
            Restarting { blocks: vec![5], away, slow: MAX_RESTART, ..Default::default() },
        ];
        for (i, effect) in effects.into_iter().enumerate() {
            let (heard, error) = run(effect);
            assert_eq!(error, None, "effect {i}");
            assert!(heard == sound().samples, "effect {i}: {} samples, the first {:?}", heard.len(), &heard[..3]);
        }
    }

    #[test]
    fn an_effect_that_does_not_stop_restarting_is_named_and_the_sound_stays_dry() {
        let often: Vec<usize> = (1..100).map(|i| i * 5).collect();
        for (blocks, away) in [(vec![1], Duration::from_secs(60)), (often, Duration::from_millis(1))] {
            let (heard, error) = run(Restarting { blocks, away, ..Default::default() });
            assert!(error.as_ref().is_some_and(|error| error.starts_with("Drive restarted itself")), "{error:?}");
            assert!(heard == sound().samples);
        }
    }
}
