use super::*;
use std::cell::Cell;

#[test]
fn choke_wav_matches_baked_short_clip_and_offset() {
    let sound = |samples, choke_frames| ScheduledSound {
        at_ms: 2.,
        end_ms: None,
        clip: Arc::new(AudioClip { samples, channels: 1, sample_rate: 44100 }),
        gain: 0.5,
        strip_id: 0,
        shape: dawsu_audio::Shape { choke_frames, ..Default::default() },
    };
    let wav = |s| render_format(vec![s], MixFormat::Wav32f, &|| false).unwrap();
    let actual = wav(sound(vec![1.; 4410], Some(220)));
    let control = wav(sound((0..220).map(|i| (219 - i) as f32 / 219.).collect(), None));
    assert_eq!(actual, control);
    let decoded = dawsu_audio::decode_bytes(actual, Some("wav")).unwrap();
    assert_eq!(decoded.samples.len(), (96 + 240) * 2);
    assert!(decoded.samples[..192].iter().all(|&x| x == 0.));
    assert!(decoded.samples[192..].iter().any(|&x| x > 0.45));
    assert_eq!(&decoded.samples[670..], &[0., 0.]);
}

#[test]
fn mix_rejects_zero_channels_or_zero_sample_rate() {
    let zero_ch = ScheduledSound {
        at_ms: 0.0,
        end_ms: None,
        clip: Arc::new(AudioClip { samples: vec![0.1, 0.2], channels: 0, sample_rate: MIX_SAMPLE_RATE }),
        gain: 1.0,
        strip_id: 0,
        shape: Default::default(),
    };
    assert!(mix(vec![zero_ch], &|| false).is_err());

    let zero_sr = ScheduledSound {
        at_ms: 0.0,
        end_ms: None,
        clip: Arc::new(AudioClip { samples: vec![0.1, 0.2], channels: 2, sample_rate: 0 }),
        gain: 1.0,
        strip_id: 0,
        shape: Default::default(),
    };
    assert!(mix(vec![zero_sr], &|| false).is_err());
}

#[test]
fn wav_encoders_sanitize_non_finite_samples_to_zero() {
    let dirty = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.25];
    let wav16 = encode_wav16(&dirty).unwrap();
    let pcm16: Vec<i16> = wav16[44..].as_chunks::<2>().0.iter().copied().map(i16::from_le_bytes).collect();
    assert_eq!(pcm16, [0, 0, 0, 8192]);

    let wav32 = encode_wav32f(&dirty).unwrap();
    let pcm32: Vec<f32> = wav32[44..].as_chunks::<4>().0.iter().copied().map(f32::from_le_bytes).collect();
    assert_eq!(pcm32, [0.0, 0.0, 0.0, 0.25]);
}

#[test]
fn encode_wav16_size_guard_rejects_riff_overflow() {
    let max_pcm16_samples = (u32::MAX as usize - 36) / 2;
    assert!(wav_data_size(max_pcm16_samples, 2).is_ok());
    assert!(wav_data_size(max_pcm16_samples + 1, 2).is_err());
    assert!(wav_data_size(usize::MAX, 2).is_err());
}

#[test]
fn render_tick_sample_ignores_passthrough_when_auto_fix_is_set() {
    let scratch = dawsu_test_support::Scratch::new("tick-autofix-passthrough");
    let wav_path = scratch.path("tick.wav");
    let raw_wav = encode_wav16(&[0.5, 0.5, 0.25, 0.25]).unwrap();
    fs::write(&wav_path, &raw_wav).unwrap();

    let osu = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:tick.wav\n";
    let file = dawsu_osu_format::OsuFile::read(osu.to_vec()).file;
    let dawsu_hitsounding::Decompiled::Done(hits) = dawsu_hitsounding::decompile(&file, &["tick.wav".to_string()], &|| false, &mut |_, _| {}) else {
        panic!("decompile failed");
    };
    let layers = [(SampleIdentity::File("tick.wav".into()), 100)];
    let passthrough_calls = Cell::new(0usize);
    let passthrough = || {
        passthrough_calls.set(passthrough_calls.get() + 1);
        Some(("ogg".to_string(), b"PASSTHROUGH".to_vec()))
    };
    // With auto_fix set (even on Wav32f), passthrough must NOT be called.
    let (ext, bytes) = render_tick_sample(&hits, &layers, &|_| Ok(wav_path.clone()), &passthrough, MixFormat::Wav32f, true, &|| false).unwrap();
    assert_eq!(passthrough_calls.get(), 0);
    assert_eq!(ext, "wav");
    assert_ne!(bytes, b"PASSTHROUGH");

    // Without auto_fix, passthrough is used.
    let (ext2, bytes2) = render_tick_sample(&hits, &layers, &|_| Ok(wav_path.clone()), &passthrough, MixFormat::Wav32f, false, &|| false).unwrap();
    assert_eq!(passthrough_calls.get(), 1);
    assert_eq!(ext2, "ogg");
    assert_eq!(bytes2, b"PASSTHROUGH");
}

#[test]
fn wav32f_round_trips_through_dawsu_audio_preserving_rate_channels_and_waveform() {
    let scratch = dawsu_test_support::Scratch::new("mix-wav32f-roundtrip");
    let frames = 256;
    let mut samples = Vec::with_capacity(frames * MIX_CHANNELS);
    for i in 0..frames {
        let t = i as f32 / MIX_SAMPLE_RATE as f32;
        samples.push((2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.75);
        samples.push((2.0 * std::f32::consts::PI * 880.0 * t).cos() * 0.5);
    }
    let encoded = encode_format(&samples, MixFormat::Wav32f).unwrap();
    assert_eq!(&encoded[0..4], b"RIFF");
    assert_eq!(&encoded[8..12], b"WAVE");
    assert_eq!(u16::from_le_bytes([encoded[20], encoded[21]]), 3); // IEEE float
    assert_eq!(u16::from_le_bytes([encoded[34], encoded[35]]), 32); // 32 bits/sample

    let path = scratch.path("float-mix.wav");
    fs::write(&path, &encoded).unwrap();
    let decoded = dawsu_audio::decode(&path).unwrap();
    assert_eq!(decoded.sample_rate, MIX_SAMPLE_RATE);
    assert_eq!(decoded.channels, MIX_CHANNELS);
    assert_eq!(decoded.samples.len(), samples.len());
    for (a, b) in decoded.samples.iter().zip(&samples) {
        assert!((a - b).abs() < 1e-6, "sample mismatch: {a} vs {b}");
    }

    let preview = decode_staged_clip(&path, &encoded);
    assert_eq!(preview.sample_rate, MIX_SAMPLE_RATE);
    assert_eq!(preview.channels, MIX_CHANNELS);
    assert_eq!(preview.samples, samples);
}

#[test]
fn ogg_vorbis_round_trips_through_dawsu_audio_and_is_byte_deterministic() {
    let scratch = dawsu_test_support::Scratch::new("mix-ogg-roundtrip");
    let frames = 4096;
    let mut samples = Vec::with_capacity(frames * MIX_CHANNELS);
    for i in 0..frames {
        let t = i as f32 / MIX_SAMPLE_RATE as f32;
        let env = (1.0 - i as f32 / frames as f32).max(0.0);
        samples.push((2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.6 * env);
        samples.push((2.0 * std::f32::consts::PI * 660.0 * t).sin() * 0.5 * env);
    }
    let first = encode_format(&samples, MixFormat::OggVorbis).unwrap();
    let second = encode_format(&samples, MixFormat::OggVorbis).unwrap();
    assert_eq!(&first[0..4], b"OggS");
    assert_eq!(first, second, "identical PCM must produce byte-identical Ogg Vorbis output");

    let path = scratch.path("vorbis-mix.ogg");
    fs::write(&path, &first).unwrap();
    let decoded = dawsu_audio::decode(&path).unwrap();
    assert_eq!(decoded.sample_rate, MIX_SAMPLE_RATE);
    assert_eq!(decoded.channels, MIX_CHANNELS);
    assert!(!decoded.samples.is_empty());
    let peak = decoded.samples.iter().fold(0.0_f32, |p, s| p.max(s.abs()));
    assert!(peak > 0.3, "decoded Ogg should preserve audible waveform, peak={peak}");

    let preview = decode_staged_clip(&path, &first);
    assert_eq!(preview.sample_rate, MIX_SAMPLE_RATE);
    assert_eq!(preview.channels, MIX_CHANNELS);
    assert_eq!(preview.samples.len(), decoded.samples.len());
}

#[test]
fn decode_staged_clip_decodes_44100_mono_wav_accurately() {
    let sample_rate: u32 = 44_100;
    let channels: u16 = 1;
    let samples: [i16; 4] = [0, 16384, -16384, 8192];
    let data_bytes = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * u32::from(channels) * 2).to_le_bytes());
    wav.extend_from_slice(&(channels * 2).to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for s in samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }

    let clip = decode_staged_clip(Path::new("mono-44k.wav"), &wav);
    assert_eq!(clip.sample_rate, 44_100, "must preserve 44.1 kHz sample rate instead of assuming 48 kHz");
    assert_eq!(clip.channels, 1, "must preserve mono channel count instead of assuming stereo");
    assert_eq!(clip.samples.len(), 4);
}

fn empty_hitsounds() -> Hitsounds {
    let file = dawsu_osu_format::OsuFile::read(Vec::new()).file;
    match dawsu_hitsounding::decompile(&file, &[], &|| false, &mut |_, _| {}) {
        dawsu_hitsounding::Decompiled::Done(h) => h,
        _ => unreachable!(),
    }
}

fn skin_hitsounds(identities: &[SampleIdentity]) -> Hitsounds {
    let mut h = empty_hitsounds();
    for id in identities {
        h.ensure_virtual_lane(id);
    }
    h
}

#[test]
fn render_role_merge_skips_only_unshadowed_full_volume_same_slot_skin_lanes() {
    let scratch = dawsu_test_support::Scratch::new("mixdown-skip-same-slot-skin");
    let soft_clap = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
    let drum_whistle = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Whistle), index: CustomIndex::new(0) };
    let drum_clap = SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(Hitsound::Clap), index: CustomIndex::new(0) };
    let soft_finish = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Finish), index: CustomIndex::new(0) };
    let source = skin_hitsounds(&[soft_clap.clone(), drum_whistle.clone(), drum_clap.clone(), soft_finish.clone()]);
    let target = empty_hitsounds();

    let wav_path = scratch.path("sample.wav");
    fs::write(&wav_path, encode_wav16(&[0.125; 4]).unwrap()).unwrap();
    let resolve = |_: &Lane| Ok(wav_path.clone());
    let empty_folder = FolderIndex::new(&[]);
    let mut clips = HashMap::new();

    // 1. Same-slot skin skipped, cross-set skin kept.
    let merge = RoleMerge {
        volume: 80,
        files: vec![
            RoleFile { set: SampleSet::Soft, role: Hitsound::Clap, layers: vec![(soft_clap.clone(), 80)] },
            RoleFile { set: SampleSet::Soft, role: Hitsound::Whistle, layers: vec![(drum_whistle.clone(), 80)] },
        ],
    };
    let rendered = render_role_merge(&source, &target, &merge, &resolve, &mut clips, true, &empty_folder, &|| false).unwrap();
    assert_eq!(rendered.volume, 80);
    assert_eq!(rendered.files.len(), 1);
    assert_eq!(rendered.files[0].0, 1);
    assert_eq!((rendered.files[0].1.0, rendered.files[0].1.1), (SampleSet::Soft, Hitsound::Whistle));
    assert_eq!(rendered.skin_slots, BTreeSet::from([(SampleSet::Soft, Hitsound::Clap)]));

    // 2. skip_same_slot_skin = false keeps both (Export behavior).
    let export_rendered = render_role_merge(&source, &target, &merge, &resolve, &mut clips, false, &empty_folder, &|| false).unwrap();
    assert_eq!(export_rendered.files.len(), 2);
    assert!(export_rendered.skin_slots.is_empty());

    // 3. Volume-scaled same-slot skin is NOT skipped.
    let scaled = RoleMerge { volume: 100, files: vec![RoleFile { set: SampleSet::Soft, role: Hitsound::Finish, layers: vec![(soft_finish.clone(), 50)] }] };
    let scaled_out = render_role_merge(&source, &target, &scaled, &resolve, &mut clips, true, &empty_folder, &|| false).unwrap();
    assert_eq!(scaled_out.files.len(), 1);
    assert!(scaled_out.skin_slots.is_empty());

    // 4. Multi-layer role is NOT skipped.
    let multi = RoleMerge {
        volume: 80,
        files: vec![RoleFile { set: SampleSet::Soft, role: Hitsound::Clap, layers: vec![(soft_clap.clone(), 80), (drum_clap.clone(), 80)] }],
    };
    let multi_out = render_role_merge(&source, &target, &multi, &resolve, &mut clips, true, &empty_folder, &|| false).unwrap();
    assert_eq!(multi_out.files.len(), 1);
    assert!(multi_out.skin_slots.is_empty());

    // 5. Bare mapset file shadowing the role prevents skipping.
    let bare_files = ["HITCLAP.OGG".to_string()];
    let bare_folder = FolderIndex::new(&bare_files);
    let shadowed = render_role_merge(&source, &target, &merge, &resolve, &mut clips, true, &bare_folder, &|| false).unwrap();
    assert_eq!(shadowed.files.len(), 2);
    assert!(shadowed.skin_slots.is_empty());
}

fn sine_wav(frames: usize, level: f32) -> Vec<u8> {
    encode_wav16(&(0..frames * 2).map(|i| level * (2.0 * std::f32::consts::PI * (i / 2) as f32 / 48.0).sin()).collect::<Vec<_>>()).unwrap()
}

fn hit(set: SampleSet, role: Hitsound, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(role), index: CustomIndex::new(index) }
}

/// A mapset with two loud hitnormals, a silent clap and the skin's drum clap, and a resolver for them.
fn mastering_fixture(scratch: &dawsu_test_support::Scratch) -> (Hitsounds, impl Fn(&Lane) -> Result<PathBuf, String> + '_) {
    let names = ["soft-hitnormal2.wav", "drum-hitnormal3.wav", "soft-hitclap2.wav", "soft-hitclap3.wav"].map(String::from);
    fs::write(scratch.path(&names[0]), sine_wav(4800, 0.8)).unwrap();
    fs::write(scratch.path(&names[1]), sine_wav(4800, 0.8)).unwrap();
    fs::write(scratch.path(&names[2]), encode_wav16(&[0.0; 4800]).unwrap()).unwrap();
    fs::write(scratch.path(&names[3]), dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV).unwrap();
    fs::write(scratch.path("skin-drum-hitclap.wav"), sine_wav(4800, 0.5)).unwrap();
    let mut source = empty_hitsounds();
    source.add_folder_samples(&names);
    source.ensure_virtual_lane(&hit(SampleSet::Drum, Hitsound::Clap, 0));
    let resolve = |lane: &Lane| {
        Ok(match &lane.source {
            LaneSource::File(name) => scratch.path(name),
            LaneSource::Skin => scratch.path("skin-drum-hitclap.wav"),
        })
    };
    (source, resolve)
}

fn decoded_peak(bytes: &[u8]) -> f32 {
    dawsu_audio::decode_bytes(bytes.to_vec(), Some("wav")).unwrap().samples.iter().fold(0.0_f32, |p, s| p.max(s.abs()))
}

/// The skin hitnormal and the kick play through one numbered WAV. Raising its
/// object volume cannot turn up a second, independent copy of the skin sound.
#[test]
fn a_skin_hitnormal_mixed_into_the_kick_matches_the_export_level() {
    let scratch = dawsu_test_support::Scratch::new("mixed-default-level");
    let skin = hit(SampleSet::Normal, Hitsound::Normal, 0);
    let kick = SampleIdentity::File("Kick.wav".into());
    let mut source = skin_hitsounds(std::slice::from_ref(&skin));
    source.add_folder_samples(&["Kick.wav".into()]);
    let target = empty_hitsounds();
    let mut clips = HashMap::new();
    let path = scratch.path("tone.wav");
    fs::write(&path, sine_wav(4800, 0.8)).unwrap();
    let resolve = |_: &Lane| Ok(path.clone());
    for (kick_level, expected_volume) in [(70, 100), (40, 91), (10, 70)] {
        let layers = [(skin.clone(), 70), (kick.clone(), kick_level)];
        let merge = dawsu_hitsounding::compile::merge_roles(&layers);
        let saved = render_role_merge(&source, &target, &merge, &resolve, &mut clips, true, &FolderIndex::new(&[]), &|| false).unwrap();
        let exported = render_layers(&source, Some(&target), &layers, &resolve, &mut clips, MixFormat::Wav16, None, &|| false).unwrap();
        assert!(saved.skin_slots.is_empty());
        assert_eq!(saved.files.len(), 1);
        let saved_peak = decoded_peak(&saved.files[0].1.3);
        let ratio = saved_peak * saved.volume as f32 / (100.0 * decoded_peak(&exported.bytes));
        let db = 20.0 * ratio.log10();
        assert!(db.abs() < 0.1, "kick {kick_level}%: Save at {}% differs from Export by {db:.3} dB", saved.volume);
        assert_eq!(saved.volume, expected_volume);
        assert!(saved_peak <= rc_master::WAV_CEILING + 1.0e-4);
        assert!((saved.notes[0].quieter_db - exported.notes.quieter_db).abs() < 0.1);
    }
}

#[test]
fn a_separate_skin_clap_keeps_the_original_volume_beside_a_mixed_hitnormal() {
    let scratch = dawsu_test_support::Scratch::new("mixed-normal-separate-clap");
    let normal = hit(SampleSet::Normal, Hitsound::Normal, 0);
    let clap = hit(SampleSet::Normal, Hitsound::Clap, 0);
    let mut source = skin_hitsounds(&[normal.clone(), clap.clone()]);
    source.add_folder_samples(&["Kick.wav".into()]);
    let merge = dawsu_hitsounding::compile::merge_roles(&[(normal, 70), (SampleIdentity::File("Kick.wav".into()), 70), (clap, 70)]);
    let path = scratch.path("tone.wav");
    let bytes = sine_wav(4800, 0.8);
    fs::write(&path, &bytes).unwrap();
    let resolve = |_: &Lane| Ok(path.clone());
    for omit_skin in [true, false] {
        let saved =
            render_role_merge(&source, &empty_hitsounds(), &merge, &resolve, &mut HashMap::new(), omit_skin, &FolderIndex::new(&[]), &|| false).unwrap();
        assert_eq!(saved.volume, 70);
        assert!(saved.notes[0].quieter_db > 4.0);
        if omit_skin {
            assert_eq!(saved.skin_slots, BTreeSet::from([(SampleSet::Normal, Hitsound::Clap)]));
        } else {
            assert_eq!(saved.files[1].1.3, bytes);
        }
    }
}

/// Owner Q3 (2026-12-10): a hit whose mix would clip is turned down under -0.3 dBTP and its
/// volume rises to `min(100, round(L / s))`; the file never back-computes `s` from the volume.
#[test]
fn a_clipping_mix_is_turned_down_and_the_volume_makes_up_for_it() {
    let scratch = dawsu_test_support::Scratch::new("mixdown-headroom-make-up");
    let (source, resolve) = mastering_fixture(&scratch);
    let target = empty_hitsounds();
    let normals = vec![(hit(SampleSet::Soft, Hitsound::Normal, 2), 50), (hit(SampleSet::Drum, Hitsound::Normal, 3), 50)];
    let merge = RoleMerge { volume: 50, files: vec![RoleFile { set: SampleSet::Soft, role: Hitsound::Normal, layers: normals.clone() }] };
    let rendered = render_role_merge(&source, &target, &merge, &resolve, &mut HashMap::new(), true, &FolderIndex::new(&[]), &|| false).unwrap();
    let peak = decoded_peak(&rendered.files[0].1.3);
    assert!(peak <= rc_master::WAV_CEILING + 1.0e-4 && peak > 0.9, "decoded peak {peak}");
    // Two 0.8 sines sum to a true peak near 1.6, so s is about 0.6 and 50 / s about 83.
    assert!((80..=86).contains(&rendered.volume), "volume {}", rendered.volume);
    assert!(rendered.notes[0].quieter_db < 0.2, "made up in full: {:?}", rendered.notes);

    // At 80 the volume caps at 100 and the rest is noted as quieter.
    let capped = RoleMerge {
        volume: 80,
        files: vec![RoleFile { set: SampleSet::Soft, role: Hitsound::Normal, layers: normals.iter().map(|(id, _)| (id.clone(), 80)).collect() }],
    };
    let rendered = render_role_merge(&source, &target, &capped, &resolve, &mut HashMap::new(), true, &FolderIndex::new(&[]), &|| false).unwrap();
    assert_eq!(rendered.volume, 100);
    assert!(decoded_peak(&rendered.files[0].1.3) <= rc_master::WAV_CEILING + 1.0e-4);
    assert!(rendered.notes[0].quieter_db > 2.0, "{:?}", rendered.notes);
}

/// A skin sound would get louder with the volume, so a hit that plays one keeps `W = L` and each
/// mix is turned down on its own; the default sound is encoded as it is.
#[test]
fn a_hit_with_a_default_sound_keeps_its_volume_and_turns_the_mix_down() {
    let scratch = dawsu_test_support::Scratch::new("mixdown-headroom-skin");
    let (source, resolve) = mastering_fixture(&scratch);
    let target = empty_hitsounds();
    let merge = RoleMerge {
        volume: 50,
        files: vec![
            RoleFile {
                set: SampleSet::Soft,
                role: Hitsound::Normal,
                layers: vec![(hit(SampleSet::Soft, Hitsound::Normal, 2), 50), (hit(SampleSet::Drum, Hitsound::Normal, 3), 50)],
            },
            RoleFile { set: SampleSet::Soft, role: Hitsound::Clap, layers: vec![(hit(SampleSet::Drum, Hitsound::Clap, 0), 30)] },
        ],
    };
    let rendered = render_role_merge(&source, &target, &merge, &resolve, &mut HashMap::new(), true, &FolderIndex::new(&[]), &|| false).unwrap();
    assert_eq!(rendered.volume, 50);
    assert!(decoded_peak(&rendered.files[0].1.3) <= rc_master::WAV_CEILING + 1.0e-4);
    assert!(rendered.notes[0].quieter_db > 4.0, "{:?}", rendered.notes);
    let skin = vec![ScheduledSound {
        at_ms: 0.0,
        end_ms: None,
        clip: dawsu_audio::decode(&scratch.path("skin-drum-hitclap.wav")).unwrap(),
        gain: 30.0 / 50.0,
        strip_id: 0,
        shape: Default::default(),
    }];
    assert_eq!(rendered.files[1].1.3, render(skin, &|| false).unwrap(), "the default sound is not mastered");
}

/// A role whose sounds are all silent (a blank among them) is the official 44-byte blank.
#[test]
fn a_silent_role_file_is_the_44_byte_blank() {
    let scratch = dawsu_test_support::Scratch::new("mixdown-silent-role");
    let (source, resolve) = mastering_fixture(&scratch);
    let merge = RoleMerge {
        volume: 60,
        files: vec![RoleFile {
            set: SampleSet::Soft,
            role: Hitsound::Clap,
            layers: vec![(hit(SampleSet::Soft, Hitsound::Clap, 2), 60), (hit(SampleSet::Soft, Hitsound::Clap, 3), 40)],
        }],
    };
    let rendered = render_role_merge(&source, &empty_hitsounds(), &merge, &resolve, &mut HashMap::new(), true, &FolderIndex::new(&[]), &|| false).unwrap();
    assert_eq!(rendered.volume, 60);
    let (_, _, extension, bytes) = &rendered.files[0].1;
    assert_eq!((extension.as_str(), bytes.as_slice()), ("wav", dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV.as_slice()));
}

/// Generate: an empty role is the 44-byte blank `.wav` even when mixes are OGG, and a default
/// sound alone is encoded as it is.
#[test]
fn render_roles_writes_the_blank_for_an_empty_role_and_keeps_a_default_sound_plain() {
    let clip = Arc::new(AudioClip { samples: vec![0.5; 4800], channels: 2, sample_rate: MIX_SAMPLE_RATE });
    let cue = || ScheduledSound { at_ms: 0.0, end_ms: None, clip: clip.clone(), gain: 0.4, strip_id: 0, shape: Default::default() };
    let roles = vec![(SampleSet::Soft, Hitsound::Normal, Vec::new(), false), (SampleSet::Soft, Hitsound::Clap, vec![cue()], true)];
    let waves = render_roles(roles, MixFormat::OggVorbis, &|| false).unwrap();
    assert_eq!(waves[0].2.bytes, dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV.to_vec());
    assert_eq!(waves[0].2.extension, "wav");
    assert_eq!(waves[1].2.bytes, render_format(vec![cue()], MixFormat::OggVorbis, &|| false).unwrap());
    assert_eq!(waves[1].2.extension, "ogg");
}
