use super::*;
use crate::{AudioClip, ScheduledSound};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[test]
fn mixer_fx_graph_pdc_aligns_512_sample_insert_with_dry_cue_and_supports_bypass_wet_and_latency_change() {
    struct DelayedGainEffect {
        delay: pdc::DelayLine,
        latency: u32,
        pending_latency: Arc<AtomicU32>,
        latency_dirty: Arc<AtomicBool>,
        changed_notify: bool,
        bypassed: Arc<AtomicBool>,
        wet_bits: Arc<AtomicU32>,
        gain: f32,
    }

    impl AudioEffectProcessor for DelayedGainEffect {
        fn process_block(&mut self, left: &mut [f32], right: &mut [f32], _sample_rate: u32, _is_playing: bool, _position_ms: f64, _speed: f64, bypassed: bool) {
            if self.latency_dirty.swap(false, Ordering::AcqRel) {
                let next = self.pending_latency.load(Ordering::Acquire);
                if next != self.latency {
                    self.latency = next;
                    self.delay.set_delay_crossfade(next as usize);
                    self.changed_notify = true;
                }
            }
            self.delay.process_block(left, right);
            if !bypassed {
                for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                    *l *= self.gain;
                    *r *= self.gain;
                }
            }
        }

        fn latency_samples(&self) -> u32 {
            self.latency
        }

        fn wet_dry(&self) -> f32 {
            f32::from_bits(self.wet_bits.load(Ordering::Relaxed))
        }

        fn is_bypassed(&self) -> bool {
            self.bypassed.load(Ordering::Relaxed)
        }

        fn take_latency_changed(&mut self) -> bool {
            std::mem::take(&mut self.changed_notify)
        }

        fn reset(&mut self) {
            self.delay.reset();
        }
    }

    let sr = 48_000;
    let bypassed = Arc::new(AtomicBool::new(false));
    let wet_bits = Arc::new(AtomicU32::new(1.0_f32.to_bits()));
    let pending_latency = Arc::new(AtomicU32::new(512));
    let latency_dirty = Arc::new(AtomicBool::new(false));
    let mut init_dl = pdc::DelayLine::new(2048, sr);
    init_dl.set_delay_immediate(512);
    let fx = DelayedGainEffect {
        delay: init_dl,
        latency: 512,
        pending_latency: Arc::clone(&pending_latency),
        latency_dirty: Arc::clone(&latency_dirty),
        changed_notify: false,
        bypassed: Arc::clone(&bypassed),
        wet_bits: Arc::clone(&wet_bits),
        gain: 0.5,
    };

    let graph = MixerFxGraph::new(
        sr,
        vec![
            FxStripSpec { id: STRIP_DRY, inserts: vec![], outputs: vec![(STRIP_HITSOUNDS, 1.0)] },
            FxStripSpec { id: STRIP_LANE_BASE, inserts: vec![FxInsertSpec::new(Box::new(fx))], outputs: vec![(STRIP_HITSOUNDS, 1.0)] },
            FxStripSpec { id: STRIP_HITSOUNDS, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
            FxStripSpec { id: STRIP_SONG, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
            FxStripSpec { id: STRIP_MASTER, inserts: vec![], outputs: vec![] },
        ],
    )
    .unwrap();
    assert_eq!(graph.total_latency_samples(), 512);

    let mut impulse = vec![0.0_f32; 2048];
    impulse[0] = 0.4;
    let clip = Arc::new(AudioClip { samples: impulse, channels: 1, sample_rate: sr });

    let mut mixer = Mixer::new(sr);
    mixer.limiter_enabled = false;
    mixer.set_fx_graph(Some(Box::new(graph)));
    mixer.cues = vec![
        ScheduledSound { at_ms: 0.0, end_ms: None, clip: clip.clone(), gain: 1.0, strip_id: STRIP_DRY, shape: Default::default() },
        ScheduledSound { at_ms: 0.0, end_ms: None, clip: clip.clone(), gain: 1.0, strip_id: STRIP_LANE_BASE, shape: Default::default() },
    ];
    mixer.playing = true;
    let mut out = vec![0.0_f32; 1024 * 2];
    mixer.render(&mut out, 2);

    // Dry (0.4) + 0.5x wet (0.2) both arrive at exact sample 512 => 0.6!
    let peak_sample = (0..1024).find(|&i| out[i * 2] > 0.1).expect("aligned impulse at 512");
    assert_eq!(peak_sample, 512);
    assert!((out[512 * 2] - 0.6).abs() < 1e-5, "got {}", out[512 * 2]);

    // Soft bypass: keeps sample 512 alignment while restoring unity dry gain (0.4 + 0.4 = 0.8).
    bypassed.store(true, Ordering::Relaxed);
    mixer.seek(0.0);
    out.fill(0.0);
    mixer.render(&mut out, 2);
    assert!((out[512 * 2] - 0.8).abs() < 1e-5, "bypassed got {}", out[512 * 2]);

    // 50% wet/dry blend: 0.4 (dry cue) + (0.5*0.4 + 0.5*0.2) = 0.4 + 0.3 = 0.7 at sample 512.
    bypassed.store(false, Ordering::Relaxed);
    wet_bits.store(0.5_f32.to_bits(), Ordering::Relaxed);
    mixer.seek(0.0);
    out.fill(0.0);
    mixer.render(&mut out, 2);
    assert!((out[512 * 2] - 0.7).abs() < 1e-5, "wet50 got {}", out[512 * 2]);

    // Dynamic latency change 512 -> 256 crossfades without NaNs and settles at 256.
    wet_bits.store(1.0_f32.to_bits(), Ordering::Relaxed);
    pending_latency.store(256, Ordering::Release);
    latency_dirty.store(true, Ordering::Release);
    let mut warm = vec![0.0_f32; 1024 * 2];
    mixer.render(&mut warm, 2);
    assert!(warm.iter().all(|s| s.is_finite()));
    assert_eq!(mixer.pdc_latency_samples(), 256);

    mixer.seek(0.0);
    out.fill(0.0);
    mixer.render(&mut out, 2);
    assert!((out[256 * 2] - 0.6).abs() < 1e-5, "relocated got {}", out[256 * 2]);
}

#[test]
fn a_waiting_graph_drops_a_delay_that_ended_before_its_first_block() {
    struct SharedDelay {
        latency: Arc<AtomicU32>,
        changed: Arc<AtomicBool>,
    }
    impl AudioEffectProcessor for SharedDelay {
        fn process_block(&mut self, _: &mut [f32], _: &mut [f32], _: u32, _: bool, _: f64, _: f64, _: bool) {
            if self.latency.swap(0, Ordering::AcqRel) != 0 {
                self.changed.store(true, Ordering::Release);
            }
        }
        fn latency_samples(&self) -> u32 {
            self.latency.load(Ordering::Acquire)
        }
        fn take_latency_changed(&mut self) -> bool {
            self.changed.swap(false, Ordering::AcqRel)
        }
    }
    let (latency, changed) = (Arc::new(AtomicU32::new(12_288)), Arc::new(AtomicBool::new(false)));
    let graph = || {
        let effect = SharedDelay { latency: latency.clone(), changed: changed.clone() };
        let strips = vec![
            FxStripSpec { id: STRIP_DRY, inserts: vec![], outputs: vec![(STRIP_HITSOUNDS, 1.0)] },
            FxStripSpec { id: STRIP_HITSOUNDS, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
            FxStripSpec { id: STRIP_SONG, inserts: vec![FxInsertSpec::new(Box::new(effect))], outputs: vec![(STRIP_MASTER, 1.0)] },
            FxStripSpec { id: STRIP_MASTER, inserts: vec![], outputs: vec![] },
        ];
        MixerFxGraph::new(48_000, strips).unwrap()
    };
    let (mut old, mut new) = (graph(), graph());
    assert_eq!((old.total_latency_samples(), new.total_latency_samples()), (12_288, 12_288));

    old.process_block(64, true, 0.0, 1.0, 1.0, &mut 0.0, &mut 0.0);
    assert_eq!(old.total_latency_samples(), 0);
    new.process_block(64, true, 0.0, 1.0, 1.0, &mut 0.0, &mut 0.0);
    assert_eq!(new.total_latency_samples(), 0, "the hits are on time after the change of graph");
}

/// Do you hear the drums twice after the effect gets its longer delay at 2.0 s?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn listen_longer_fx_delay() {
    use crate::RtBenchHarness;
    use std::io::Write;

    const RATE: usize = 32_000; // Exactly 125 callbacks to the change.
    const LONG: usize = 12_288;
    struct SongDelay {
        line: pdc::DelayLine,
        latency: usize,
        changed: bool,
    }
    impl AudioEffectProcessor for SongDelay {
        fn process_block(&mut self, left: &mut [f32], right: &mut [f32], _: u32, _: bool, position_ms: f64, _: f64, _: bool) {
            if self.latency == 0 && position_ms >= 2000.0 {
                self.latency = LONG;
                self.line.reset();
                self.line.set_delay_immediate(LONG);
                self.changed = true;
            }
            self.line.process_block(left, right);
        }
        fn latency_samples(&self) -> u32 {
            self.latency as u32
        }
        fn take_latency_changed(&mut self) -> bool {
            std::mem::take(&mut self.changed)
        }
    }
    let graph = |latency| {
        let mut line = pdc::DelayLine::new(LONG, RATE as u32);
        line.set_delay_immediate(latency);
        let effect = SongDelay { line, latency, changed: false };
        let insert = FxInsertSpec::new(Box::new(effect));
        let strips = vec![
            FxStripSpec { id: STRIP_DRY, inserts: vec![], outputs: vec![(STRIP_HITSOUNDS, 1.0)] },
            FxStripSpec { id: STRIP_HITSOUNDS, inserts: vec![], outputs: vec![(STRIP_MASTER, 1.0)] },
            FxStripSpec { id: STRIP_SONG, inserts: vec![insert], outputs: vec![(STRIP_MASTER, 1.0)] },
            FxStripSpec { id: STRIP_MASTER, inserts: vec![], outputs: vec![] },
        ];
        Some(Box::new(MixerFxGraph::new(RATE as u32, strips).unwrap()))
    };
    let dir = std::path::PathBuf::from(std::env::var_os("DAWSU_LISTEN").unwrap()).join("delay");
    std::fs::create_dir_all(&dir).unwrap();
    let mono = |samples| Arc::new(AudioClip { samples, channels: 1, sample_rate: RATE as u32 });
    let drum = mono(
        (0..RATE / 10)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                0.34 * (-55.0 * t).exp() * (std::f32::consts::TAU * (210.0 - 750.0 * t) * t).sin()
            })
            .collect(),
    );
    let mut song = vec![0.0; RATE * 8];
    let mut cues = Vec::new();
    for beat in 0..15 {
        let start = RATE / 4 + beat * RATE / 2;
        song[start..start + drum.samples.len()].copy_from_slice(&drum.samples);
        cues.push(ScheduledSound {
            at_ms: (250 + beat * 500) as f64,
            end_ms: None,
            clip: drum.clone(),
            gain: 1.0,
            strip_id: STRIP_DRY,
            shape: Default::default(),
        });
    }
    let song = mono(song);
    let mut reference = Vec::new();
    for name in ["reference", "new", "broken"] {
        let mut engine = RtBenchHarness::new(RATE as u32, 2);
        let load = engine.prepare_load(Some(song.clone()), cues.clone(), 1.0);
        engine.push_prepared_load(load);
        engine.gains(1.0, 1.0);
        engine.set_fx_graph(graph(if name == "reference" { LONG } else { 0 }));
        engine.play(true);
        let mut out = vec![0.0; RATE * 8 * 2];
        for (block, buf) in out.as_chunks_mut::<{ 512 * 2 }>().0.iter_mut().enumerate() {
            // Stand in for the application's poll and swap. The broken graph stays in use.
            if block * 512 == 2 * RATE && name == "new" {
                engine.set_fx_graph(graph(LONG));
            }
            engine.fill(buf);
        }
        if name == "reference" {
            reference = out.clone();
        } else if name == "broken" {
            // The cue at 3.25 s arrives 4096 frames before its matching drum.
            let early = (3 * RATE + RATE / 4 + 8192) * 2;
            assert!(reference[early + 8192..early + 8192 + 640].iter().any(|s| s.abs() > 0.1));
            assert!((early..early + 640).any(|i| out[i].abs() > 0.1 && reference[i].abs() < 0.001));
        }
        let size = (out.len() * 2) as u32;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + size).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
        wav.extend((RATE as u32).to_le_bytes());
        wav.extend((RATE as u32 * 4).to_le_bytes());
        wav.extend(b"\x04\0\x10\0data");
        wav.extend(size.to_le_bytes());
        wav.extend(out.iter().flat_map(|s| ((s * 32767.0) as i16).to_le_bytes()));
        std::fs::File::create_new(dir.join(format!("{name}.wav"))).unwrap().write_all(&wav).unwrap();
    }
}
