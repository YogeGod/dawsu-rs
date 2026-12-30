//! Verifies that the real-time `StreamRender::fill` callback path performs zero Rust heap
//! allocations or deallocations across 1,000 audio buffers exercising transport, seek, cycle,
//! pitch-preserving 2.0x speed stretching, auditions, Listen, and live VST3 swaps.
//!
//! Boundary: Rust's `#[global_allocator]` intercepts all Rust heap allocations/deallocations.
//! C++ `signalsmith-stretch` STL buffers are pre-warmed off-thread in `SongStretcher::new` and
//! capped at `2.0x` playback speed (verified separately by source audit).

use dawsu_audio::{
    AudioClip, AudioEffectProcessor, FxInsertSpec, FxStripSpec, LiveAudioSource, MixerFxGraph, RtBenchHarness, STRIP_DRY, STRIP_HITSOUNDS, STRIP_LANE_BASE,
    STRIP_MASTER, STRIP_SONG, ScheduledSound,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

struct CountingAllocator;

thread_local! {
    static COUNT_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static ALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
    static DEALLOC_COUNT: Cell<usize> = const { Cell::new(0) };
}

#[global_allocator]
static GLOBAL: CountingAllocator = CountingAllocator;

#[inline]
fn record_alloc() {
    let _ = COUNT_ACTIVE.try_with(|active| {
        if active.get() {
            let _ = ALLOC_COUNT.try_with(|c| c.set(c.get() + 1));
        }
    });
}

#[inline]
fn record_dealloc() {
    let _ = COUNT_ACTIVE.try_with(|active| {
        if active.get() {
            let _ = DEALLOC_COUNT.try_with(|c| c.set(c.get() + 1));
        }
    });
}

/// Scoped per-thread allocation counter guard so parallel tests never cross-contaminate
/// or disable each other's RT zero-alloc checks, and panics always restore `COUNT_ACTIVE`.
struct AllocCountGuard;

impl AllocCountGuard {
    fn start() -> Self {
        ALLOC_COUNT.with(|c| c.set(0));
        DEALLOC_COUNT.with(|c| c.set(0));
        COUNT_ACTIVE.with(|c| c.set(true));
        Self
    }

    fn finish(self) -> (usize, usize) {
        drop(self);
        (ALLOC_COUNT.with(Cell::get), DEALLOC_COUNT.with(Cell::get))
    }
}

impl Drop for AllocCountGuard {
    fn drop(&mut self) {
        COUNT_ACTIVE.with(|c| c.set(false));
    }
}

// SAFETY: Delegates all allocations directly to `System` while counting allocations
// on the calling thread when `COUNT_ACTIVE` is enabled via `const` native TLS.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_alloc();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record_dealloc();
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_alloc();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_alloc();
        record_dealloc();
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

struct SilentLiveSource;

impl LiveAudioSource for SilentLiveSource {
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], _sample_rate: u32, _is_playing: bool) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            *l = 0.05;
            *r = -0.05;
        }
    }
}

fn sine_clip(sample_rate: u32, frames: usize, channels: usize, freq_hz: f32) -> Arc<AudioClip> {
    let mut samples = Vec::with_capacity(frames * channels);
    for i in 0..frames {
        let s = (2.0 * std::f32::consts::PI * freq_hz * i as f32 / sample_rate as f32).sin() * 0.25;
        for _ in 0..channels {
            samples.push(s);
        }
    }
    Arc::new(AudioClip { samples, channels, sample_rate })
}

#[test]
fn audio_callback_performs_zero_rust_allocations_over_1000_buffers() {
    let sample_rate = 48_000;
    let channels = 2;
    let song = sine_clip(sample_rate, sample_rate as usize * 8, channels, 440.0);
    let cue_clip = sine_clip(sample_rate, 1024, 1, 880.0);
    let listen_clip = sine_clip(sample_rate, 2048, 2, 220.0);
    let cues: Vec<ScheduledSound> = (0..64)
        .map(|i| ScheduledSound { at_ms: i as f64 * 100.0, end_ms: None, clip: cue_clip.clone(), gain: 0.7, strip_id: 0, shape: Default::default() })
        .collect();

    // Off-thread setup: build schedule + live sources outside the RT callback measurement.
    let mut harness = RtBenchHarness::new(sample_rate, channels);
    let prebuilt_load = harness.prepare_load(Some(song.clone()), cues.clone(), 2.0);
    let mut out = vec![0.0_f32; 512 * channels];

    // Push initial state and live source before measuring, then push further pre-built
    // RT-safe commands mid-run without allocating inside the measured section.
    harness.push_prepared_load(prebuilt_load);
    harness.set_live_source(Some(Box::new(SilentLiveSource)));
    harness.set_keysounds_live_source(Some(Box::new(SilentLiveSource)));
    harness.play(true);
    harness.cycle(Some((100.0, 2500.0)));
    harness.keep_pitch(true);

    // Pre-allocate second Load slot & schedule before entering RT measurement.
    let prebuilt_reload = harness.prepare_load(Some(song), cues, 1.5);
    let mut reload_opt = Some(prebuilt_reload);

    // Single warm-up buffer to ensure OS page commit before strict measurement.
    harness.fill(&mut out);

    let guard = AllocCountGuard::start();

    for i in 0..1000 {
        match i {
            100 => harness.seek(500.0),
            120 => harness.set_sync_rate_ratio(1.02),
            150 => harness.set_spectrum_tap_enabled(true),
            180 => harness.set_sync_rate_ratio(0.98),
            // The test keeps a handle on both clips, so the callback is never the one that frees them.
            200 => harness.audition(cue_clip.clone(), 0.8),
            250 => harness.stop_auditions(),
            300 => harness.listen(Some(listen_clip.clone())),
            400 => harness.keep_pitch(false),
            500 => {
                if let Some(load) = reload_opt.take() {
                    harness.push_prepared_load(load);
                }
            }
            600 => harness.set_live_source(None),
            650 => harness.set_keysounds_live_source(None),
            700 => harness.set_spectrum_tap_enabled(false),
            750 => harness.keep_pitch(true),
            800 => harness.set_sync_rate_ratio(1.0),
            900 => harness.play(false),
            _ => {}
        }
        harness.fill(&mut out);
    }

    let (allocs, deallocs) = guard.finish();

    // Non-RT retirement happens cleanly outside the RT callback window.
    harness.drain_retired();

    assert_eq!(allocs, 0, "expected 0 Rust heap allocations inside RT callback, observed {allocs}");
    assert_eq!(deallocs, 0, "expected 0 Rust heap deallocations inside RT callback, observed {deallocs}");
}

#[test]
fn reversed_cycle_skip_performs_zero_rust_allocations() {
    let sample_rate = 48_000;
    let channels = 2;
    let song = sine_clip(sample_rate, sample_rate as usize * 8, channels, 440.0);
    let mut harness = RtBenchHarness::new(sample_rate, channels);
    let load = harness.prepare_load(Some(song), Vec::new(), 1.0);
    let mut out = vec![0.0_f32; 512 * channels];
    harness.push_prepared_load(load);
    harness.set_live_source(Some(Box::new(SilentLiveSource)));
    // R = 100 ms before L = 2500 ms: playback skips 100..2500 every time it passes R.
    harness.cycle(Some((2500.0, 100.0)));
    harness.play(true);
    harness.fill(&mut out);

    let guard = AllocCountGuard::start();
    for i in 0..400 {
        if i % 100 == 0 {
            harness.seek(0.0);
        }
        harness.fill(&mut out);
    }
    let (allocs, deallocs) = guard.finish();
    harness.drain_retired();

    assert!(harness.cycle_wraps() >= 4, "each pass over R must skip to L, got {} skips", harness.cycle_wraps());
    assert_eq!(allocs, 0, "expected 0 Rust heap allocations inside RT callback, observed {allocs}");
    assert_eq!(deallocs, 0, "expected 0 Rust heap deallocations inside RT callback, observed {deallocs}");
}

struct RtFxDelayPlugin {
    latency: u32,
    latency_dirty: Arc<AtomicBool>,
}

impl AudioEffectProcessor for RtFxDelayPlugin {
    fn process_block(&mut self, left: &mut [f32], right: &mut [f32], _sample_rate: u32, _is_playing: bool, _position_ms: f64, _speed: f64, bypassed: bool) {
        if !bypassed {
            for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                *l *= 0.9;
                *r *= 0.9;
            }
        }
    }

    fn latency_samples(&self) -> u32 {
        self.latency
    }

    fn take_latency_changed(&mut self) -> bool {
        if self.latency_dirty.swap(false, Ordering::AcqRel) {
            self.latency = if self.latency == 512 { 256 } else { 512 };
            true
        } else {
            false
        }
    }
}

#[test]
fn audio_callback_with_fx_graph_and_dynamic_pdc_performs_zero_rust_allocations() {
    let sample_rate = 48_000;
    let channels = 2;
    let song = sine_clip(sample_rate, sample_rate as usize * 4, channels, 440.0);
    let cue_clip = sine_clip(sample_rate, 1024, 1, 880.0);
    let cues: Vec<ScheduledSound> = (0..32)
        .map(|i| ScheduledSound {
            at_ms: i as f64 * 100.0,
            end_ms: None,
            clip: cue_clip.clone(),
            gain: 0.7,
            strip_id: if i % 2 == 0 { STRIP_LANE_BASE } else { STRIP_DRY },
            shape: Default::default(),
        })
        .collect();

    let latency_dirty = Arc::new(AtomicBool::new(false));
    let graph = MixerFxGraph::new(
        sample_rate,
        vec![
            FxStripSpec { id: STRIP_DRY, inserts: vec![], outputs: vec![(STRIP_HITSOUNDS, 1.0)] },
            FxStripSpec {
                id: STRIP_LANE_BASE,
                inserts: vec![FxInsertSpec::new(Box::new(RtFxDelayPlugin { latency: 512, latency_dirty: Arc::clone(&latency_dirty) }))],
                outputs: vec![(STRIP_HITSOUNDS, 1.0)],
            },
            FxStripSpec { id: STRIP_HITSOUNDS, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
            FxStripSpec { id: STRIP_SONG, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
            FxStripSpec { id: STRIP_MASTER, inserts: vec![], outputs: vec![] },
        ],
    )
    .unwrap();

    let mut harness = RtBenchHarness::new(sample_rate, channels);
    let load = harness.prepare_load(Some(song), cues, 1.0);
    harness.push_prepared_load(load);
    harness.set_fx_graph(Some(Box::new(graph)));
    harness.play(true);
    let mut out = vec![0.0_f32; 512 * channels];
    harness.fill(&mut out);

    let guard = AllocCountGuard::start();

    for i in 0..500 {
        if i == 250 {
            latency_dirty.store(true, Ordering::Release);
        }
        harness.fill(&mut out);
    }

    let (allocs, deallocs) = guard.finish();
    harness.drain_retired();

    assert_eq!(harness.pdc_latency_samples(), 256);
    assert_eq!(allocs, 0, "expected 0 allocs with MixerFxGraph + kLatencyChanged, got {allocs}");
    assert_eq!(deallocs, 0, "expected 0 deallocs with MixerFxGraph + kLatencyChanged, got {deallocs}");
}

#[test]
fn counting_allocator_catches_alloc_and_dealloc_on_current_thread() {
    let guard = AllocCountGuard::start();
    let boxed = std::hint::black_box(Box::new([1_u64; 8]));
    drop(boxed);
    let (allocs, deallocs) = guard.finish();
    assert!(allocs >= 1, "expected Box::new to record an allocation, got {allocs}");
    assert!(deallocs >= 1, "expected drop(Box) to record a deallocation, got {deallocs}");
}

#[test]
fn mapper_27_capture_is_transparent_and_allocation_free() {
    for fx in [false, true] {
        for speed in [1.0, 0.5] {
            let run = |capture: bool| {
                let mut h = RtBenchHarness::new(48000, 2);
                let mut samples = vec![0.; 96000];
                samples[4800..5400].fill(1.25);
                samples[62400..62500].fill(2.);
                let load = h.prepare_load(Some(Arc::new(AudioClip { samples, channels: 1, sample_rate: 48000 })), vec![], speed);
                h.push_prepared_load(load);
                h.keep_pitch(false);
                if fx {
                    let graph = MixerFxGraph::new(
                        48000,
                        vec![
                            FxStripSpec { id: STRIP_DRY, inserts: vec![], outputs: vec![(STRIP_HITSOUNDS, 1.)] },
                            FxStripSpec { id: STRIP_HITSOUNDS, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.)] },
                            FxStripSpec { id: STRIP_SONG, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.)] },
                            FxStripSpec { id: STRIP_MASTER, inserts: vec![], outputs: vec![] },
                        ],
                    )
                    .unwrap();
                    h.set_fx_graph(Some(Box::new(graph)));
                }
                h.cycle(Some((0., 1800.)));
                h.play(true);
                let pass = capture.then(|| h.measure_loop());
                let mut out = vec![0.; (1801. * 96. / speed) as usize];
                let guard = AllocCountGuard::start();
                for chunk in out.chunks_mut(512) {
                    h.fill(chunk);
                }
                assert_eq!(guard.finish(), (0, 0));
                if let Some(mut pass) = pass {
                    let trace = pass.gain_trace().unwrap();
                    let trough = trace.iter().copied().fold(1., f32::min);
                    assert!((trough - dawsu_audio::MASTER_LIMITER_CEILING / 2.).abs() < 0.001);
                    assert!(trace.windows(2).any(|p| p[0] < 0.8 && p[1] > p[0]));
                    let dips = pass.ranked().unwrap().unwrap();
                    assert_eq!(dips.len(), 2);
                    for (dip, time, peak) in [(&dips[0], 1300., 2.), (&dips[1], 100., 1.25)] {
                        assert!((dip.ms - time).abs() < 0.03, "{dip:?}");
                        assert!((dip.gain - dawsu_audio::MASTER_LIMITER_CEILING / peak).abs() < 0.001);
                    }
                    h.gains(0.5, 1.);
                    h.fill(&mut out[..8]);
                    assert!(pass.ranked().is_err());
                } else {
                    h.gains(0.5, 1.);
                    h.fill(&mut out[..8]);
                }
                out
            };
            assert!(run(true) == run(false));
        }
    }
}

#[test]
fn choke_rt_and_inspection_match_baked_audio_without_allocating() {
    use dawsu_audio::{Passage, Shape};
    let source = sine_clip(44100, 4410, 2, 1700.);
    let end = 220;
    let mut baked = (*source).clone();
    baked.samples.truncate(end * 2);
    for (i, s) in baked.samples.iter_mut().enumerate() {
        *s *= (end - 1 - i / 2) as f32 / (end - 1) as f32;
    }
    let cue = |clip, choke_frames| ScheduledSound {
        at_ms: 20.,
        end_ms: None,
        clip,
        gain: 0.6,
        strip_id: STRIP_DRY,
        shape: Shape { sides: [1., 0.4], cut_ms: None, choke_frames },
    };
    let scheduled = cue(source, Some(end));
    let baked = cue(Arc::new(baked), None);
    let inspect = |sound| {
        Passage { song: Some(sine_clip(48000, 4800, 1, 440.)), offset_ms: -5., song_gain: 1., hits_gain: 1., sounds: vec![sound], selected: 0 }
            .render(&AtomicBool::new(false))
            .unwrap()[0]
            .samples
            .clone()
    };
    assert_eq!(inspect(scheduled.clone()), inspect(baked.clone()));
    for fx in [false, true] {
        for speed in [1., 0.5] {
            for elapsed in [0., 2., 6.] {
                let render = |sound| {
                    let mut h = RtBenchHarness::new(48000, 2);
                    let load = h.prepare_load(None, vec![sound], speed);
                    h.push_prepared_load(load);
                    if fx {
                        let graph = MixerFxGraph::new(
                            48000,
                            vec![
                                FxStripSpec { id: STRIP_DRY, inserts: vec![], outputs: vec![(STRIP_HITSOUNDS, 1.)] },
                                FxStripSpec { id: STRIP_HITSOUNDS, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.)] },
                                FxStripSpec { id: STRIP_SONG, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.)] },
                                FxStripSpec { id: STRIP_MASTER, inserts: vec![], outputs: vec![] },
                            ],
                        )
                        .unwrap();
                        h.set_fx_graph(Some(Box::new(graph)));
                    }
                    h.seek(20. + elapsed * speed);
                    h.play(true);
                    let mut out = [0.; 1024];
                    let guard = AllocCountGuard::start();
                    h.fill(&mut out);
                    assert_eq!(guard.finish(), (0, 0));
                    out
                };
                let actual = render(scheduled.clone());
                assert_eq!(actual, render(baked.clone()));
                assert_eq!(actual.iter().any(|&x| x != 0.), elapsed < 5.);
                assert!(actual[480..].iter().all(|&x| x == 0.));
            }
        }
    }
}

#[path = "rt_no_alloc/limiter_navigation.rs"]
mod limiter_navigation;

#[test]
fn matching_samples_seek_and_choke_without_callback_allocations() {
    for speed in [0.5, 1.5] {
        let mut h = RtBenchHarness::new(8000, 2);
        let sound = ScheduledSound {
            at_ms: 0.0,
            end_ms: None,
            clip: Arc::new(AudioClip { samples: vec![0.5; 32], channels: 1, sample_rate: 4000 }),
            gain: 1.0,
            strip_id: STRIP_DRY,
            shape: dawsu_audio::Shape { choke_frames: Some(8), ..Default::default() },
        };
        let load = h.prepare_load_with_sample_speed(None, vec![sound], speed, true);
        h.push_prepared_load(load);
        h.play(true);
        h.seek(1.0);
        let mut out = [0.0; 64];
        let guard = AllocCountGuard::start();
        h.fill(&mut out);
        h.seek(2.0);
        let mut at_end = [0.0; 2];
        h.fill(&mut at_end);
        assert_eq!(guard.finish(), (0, 0));
        // At 1 ms the source is four frames into its eight-frame release.
        assert!((out[0] - 0.5 * 3.0 / 7.0).abs() < 1e-6);
        let silent = (6.0 / speed).ceil() as usize;
        assert!(out[(silent - 1) * 2] > 0.0);
        assert!(out[silent * 2..].iter().all(|&x| x == 0.0));
        assert_eq!(at_end, [0.0; 2]);
    }
}
