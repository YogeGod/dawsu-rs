use super::*;

fn cue(samples: Vec<f32>, gain: f32) -> ScheduledSound {
    ScheduledSound {
        at_ms: 0.0,
        end_ms: None,
        clip: Arc::new(AudioClip { samples, channels: 2, sample_rate: MIX_SAMPLE_RATE }),
        gain,
        strip_id: 0,
        shape: Default::default(),
    }
}

/// A stereo 1 kHz sine of `frames` frames peaking at `level`, after `silence` frames of silence.
fn burst(silence: usize, frames: usize, level: f32) -> Vec<f32> {
    let mut pcm = vec![0.0; silence * 2];
    pcm.extend((0..frames * 2).map(|i| level * (2.0 * std::f32::consts::PI * (i / 2) as f32 / 48.0).sin()));
    pcm
}

fn decoded_peak(bytes: &[u8], ext: &str) -> f32 {
    let clip = dawsu_audio::decode_bytes(bytes.to_vec(), Some(ext)).unwrap();
    clip.samples.iter().fold(0.0_f32, |p, s| p.max(s.abs()))
}

#[test]
fn a_mix_that_would_clip_is_turned_down_under_the_ceiling() {
    let loud = burst(0, 4800, 0.8);
    // Today's mix clamps two 0.8 sounds at full scale; mastering keeps the overshoot and turns it down.
    let pcm = mix_unclamped(vec![cue(loud.clone(), 1.0), cue(loud.clone(), 1.0)], &|| false).unwrap();
    assert!(pcm.iter().any(|s| s.abs() > 1.5), "the overshoot is measured, not clamped");
    for format in [MixFormat::Wav16, MixFormat::Wav32f] {
        let rendered = master(vec![cue(loud.clone(), 1.0), cue(loud.clone(), 1.0)], format, &|| false).unwrap();
        let peak = decoded_peak(&rendered.bytes, rendered.extension);
        assert!(peak <= WAV_CEILING + 1.0e-4, "{format:?} decoded peak {peak}");
        assert!(peak > 0.9, "turned down only as far as needed: {peak}");
        assert!(rendered.notes.quieter_db > 4.0, "{:?}", rendered.notes);
    }
    let ogg = master(vec![cue(loud.clone(), 1.0), cue(loud, 1.0)], MixFormat::OggVorbis, &|| false).unwrap();
    assert!(decoded_peak(&ogg.bytes, "ogg") <= 1.0, "an OGG mix never clips when decoded");
}

#[test]
fn a_mix_that_needs_no_fix_keeps_todays_bytes() {
    let cues = || vec![cue(burst(0, 2400, 0.3), 1.0), cue(burst(0, 2400, 0.2), 0.5)];
    for format in [MixFormat::Wav16, MixFormat::Wav32f, MixFormat::OggVorbis] {
        let today = encode_format(&mix(cues(), &|| false).unwrap(), format).unwrap();
        let rendered = master(cues(), format, &|| false).unwrap();
        assert_eq!(rendered.bytes, today, "{format:?}");
        assert_eq!(rendered.notes, MixNotes::default());
    }
}

#[test]
fn a_silent_mix_is_the_official_44_byte_blank_wav_in_every_format() {
    for format in [MixFormat::Wav16, MixFormat::Wav32f, MixFormat::OggVorbis] {
        let rendered = master(vec![cue(vec![0.0; 4800], 1.0), cue(vec![1.0e-6; 480], 1.0)], format, &|| false).unwrap();
        assert_eq!(rendered.bytes, STANDARD_SILENT_WAV.to_vec(), "{format:?}");
        assert_eq!(rendered.bytes.len(), 44);
        assert_eq!(rendered.extension, "wav", "{format:?}");
        assert_eq!(extension_of(&rendered.bytes, format), "wav");
    }
    assert_eq!(extension_of(&[1, 2, 3], MixFormat::OggVorbis), "ogg");
}

#[test]
fn a_quiet_mix_is_kept_and_noted_not_blanked() {
    let rendered = master(vec![cue(burst(0, 2400, 0.005), 1.0)], MixFormat::Wav16, &|| false).unwrap();
    assert_ne!(rendered.bytes, STANDARD_SILENT_WAV.to_vec());
    assert!(rendered.notes.quiet);
}

#[test]
fn each_file_loses_its_own_leading_silence_and_a_late_peak_is_noted() {
    // 10 ms of silence before the sound: all of it is cut, Mapset Verifier then shows no delay.
    let rendered = finish(burst(480, 2400, 0.5), 1.0);
    assert!((rendered.notes.trimmed_ms - 10.0).abs() < 0.05, "{:?}", rendered.notes);
    assert_eq!(dawsu_audio::hit_start::delay_ms(&rendered.pcm, MIX_CHANNELS, MIX_SAMPLE_RATE), 0);
    assert_eq!(rendered.notes.late_impact_ms, None);
    assert_eq!(first_frame(&rendered.pcm, TRIM_THRESHOLD), Some(0));

    // A quiet start at 2 ms and the loud part at 12 ms: the trim stops at the quiet start, the
    // layers keep their gap, and the late peak is noted.
    let mut late = burst(96, 480, 0.01);
    late.extend(burst(0, 2400, 0.8));
    let rendered = finish(late, 1.0);
    assert!((rendered.notes.trimmed_ms - 2.0).abs() < 0.1, "{:?}", rendered.notes);
    let impact = rendered.notes.late_impact_ms.expect("still late");
    assert!(impact > 9.5 && impact < 10.5, "{impact}");
}

#[test]
fn a_quiet_file_keeps_its_soft_attack_and_2_4_0s_version_is_known() {
    // 10 ms of silence, then a 3 ms rise to a quiet level.
    let soft = |level: f32, frames: usize| -> Vec<f32> {
        let mut pcm = vec![0.0; 960];
        pcm.extend((0..frames).flat_map(|i| [level * ((i + 1) as f32 / 144.0).min(1.0); 2]));
        pcm
    };
    for level in [0.005, 0.0005] {
        let pcm = soft(level, 2_400);
        let finished = finish(pcm.clone(), 1.0);
        assert_eq!(finished.pcm, pcm[960..], "peak {level}: only the silence is cut");
        let first = pcm.iter().position(|s| *s >= TRIM_THRESHOLD).map_or(0, |i| i / 2 - 24);
        assert_eq!(finished.with_margin.as_deref(), Some(&pcm[first * 2..]));
    }
    let short = finish(soft(0.5, 200), 1.0);
    assert_eq!((short.pcm.len(), short.with_margin.map(|pcm| pcm.len())), (2_400, Some(2_400)), "both are padded to 25 ms");
    assert_eq!(finish(burst(0, 2_400, 0.5), 1.0).with_margin, None);
}

#[test]
fn a_short_file_is_padded_to_25_ms_and_1024_bytes() {
    let rendered = master(vec![cue(burst(0, 10, 0.5), 1.0)], MixFormat::Wav16, &|| false).unwrap();
    assert!(rendered.bytes.len() >= MIN_FILE_BYTES);
    let frames = (rendered.bytes.len() - 44) / 4;
    assert!(frames as f64 >= MIN_DURATION_MS * 48.0, "{frames}");
}

/// Mono 44.1 kHz sources of odd length, one with NaN: mixed to 48 kHz stereo, mastered whole
/// frames, cleaned, trimmed and padded like any other file.
#[test]
fn mono_44k_odd_length_and_nan_sources_master_cleanly() {
    let mono = |silence: usize, frames: usize, level: f32| -> Vec<f32> {
        let mut pcm = vec![0.0; silence];
        pcm.extend((0..frames).map(|i| level * (2.0 * std::f32::consts::PI * i as f32 / 44.1).sin()));
        pcm
    };
    let mono_cue = |samples: Vec<f32>| ScheduledSound {
        at_ms: 0.0,
        end_ms: None,
        clip: Arc::new(AudioClip { samples, channels: 1, sample_rate: 44_100 }),
        gain: 1.0,
        strip_id: 0,
        shape: Default::default(),
    };
    let mut broken = mono(441, 221, 0.9);
    broken[500] = f32::NAN;
    broken.push(f32::INFINITY);
    let pcm = mix_unclamped(vec![mono_cue(mono(441, 1101, 0.9)), mono_cue(broken)], &|| false).unwrap();
    let scale = headroom(&pcm, WAV_CEILING);
    assert!(scale < 1.0, "two 0.9 layers are turned down: {scale}");
    let finished = finish(pcm, scale);
    assert!(!finished.silent);
    assert!(finished.pcm.iter().all(|s| s.is_finite()));
    assert_eq!(finished.pcm.len() % MIX_CHANNELS, 0);
    assert!((finished.notes.trimmed_ms - 10.0).abs() < 0.1, "{:?}", finished.notes);
    assert!(finished.pcm.len() / MIX_CHANNELS >= frames_for_ms(MIN_DURATION_MS));
    let wav = encode(&finished, MixFormat::Wav16).unwrap().1;
    assert!(decoded_peak(&wav, "wav") <= WAV_CEILING + 1.0e-4);
    // An odd sample count (half a frame) is cut to whole frames before anything else.
    assert_eq!(finish(burst(0, 1200, 0.5).into_iter().chain([0.5]).collect(), 1.0).pcm.len() % MIX_CHANNELS, 0);
}

#[test]
fn a_blank_file_is_recognised_on_disk() {
    let scratch = dawsu_test_support::Scratch::new("rc-master-blank");
    let blank = scratch.path("blank.wav");
    std::fs::write(&blank, STANDARD_SILENT_WAV).unwrap();
    assert!(is_blank_file(&blank));
    assert_eq!(decode_or_blank(&blank, &|| false).unwrap().samples, [0.0; MIX_CHANNELS]);
    let sound = scratch.path("sound.wav");
    std::fs::write(&sound, crate::mixdown::encode_wav16(&burst(0, 100, 0.5)).unwrap()).unwrap();
    assert!(!is_blank_file(&sound));
    assert!(decode_or_blank(&scratch.path("missing.wav"), &|| false).is_err());
}
