use super::*;
use crate::bounce::write_wav_i16;
use dawsu_test_support::Scratch;

fn sine_stereo(freq_hz: f32, sr: u32, frames: usize, amp: f32) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let v = (2.0 * std::f32::consts::PI * freq_hz * i as f32 / sr as f32).sin() * amp;
        out.push(v);
        out.push(v);
    }
    out
}

#[test]
fn parses_sfz_note_names_and_numbers() {
    assert_eq!(parse_sfz_note("60"), Some(60));
    assert_eq!(parse_sfz_note("c4"), Some(60));
    assert_eq!(parse_sfz_note("C#4"), Some(61));
    assert_eq!(parse_sfz_note("bb3"), Some(58));
    assert_eq!(parse_sfz_note("A4"), Some(69));
    assert_eq!(parse_sfz_note("128"), None);
}

#[test]
fn a_note_with_several_takes_plays_the_first_one() {
    let text = "<group> key=60 seq_length=2\n<region> seq_position=1 sample=a1.wav\n<region> seq_position=2 sample=a2.wav\n\
                    <group> key=62\n<region> hirand=0.5 sample=b1.wav\n<region> lorand=0.5 sample=b2.wav\n<region> key=64 sample=c.wav\n\
                    <group> key=65 seq_position=2\n<region> lorand=0.0 sample=d2.wav\n<group> key=66 lorand=0.5\n<region> seq_position=1 sample=e2.wav";
    let inst = SfzInstrument::parse(text, Path::new("kit"), "Takes").unwrap();
    let samples: Vec<_> = inst.regions.iter().map(|r| r.sample_path.file_name().unwrap().to_str().unwrap()).collect();
    assert_eq!(samples, ["a1.wav", "b1.wav", "c.wav"]);
}

#[test]
fn parses_and_renders_sfz_velocity_layers_pitch_shift_and_choke_groups() {
    let scratch = Scratch::new("sfz-render");
    let samples_dir = scratch.path("samples");
    fs::create_dir_all(&samples_dir).unwrap();
    let soft_wav = samples_dir.join("piano soft.wav");
    let loud_wav = samples_dir.join("piano loud.wav");
    let open_hat_wav = samples_dir.join("hat_open.wav");
    let closed_hat_wav = samples_dir.join("hat_closed.wav");

    write_wav_i16(&soft_wav, &sine_stereo(440.0, 48_000, 12_000, 0.25), 48_000, None).unwrap();
    write_wav_i16(&loud_wav, &sine_stereo(440.0, 48_000, 12_000, 0.8), 48_000, None).unwrap();
    write_wav_i16(&open_hat_wav, &sine_stereo(2000.0, 48_000, 24_000, 0.7), 48_000, None).unwrap();
    write_wav_i16(&closed_hat_wav, &sine_stereo(4000.0, 48_000, 2_400, 0.6), 48_000, None).unwrap();

    let sfz_text = r#"
// Minimal multi-layer SFZ fixture
<control>
default_path=samples/

<global>
ampeg_attack=0.001
ampeg_release=0.02

<group>
lokey=c4 hikey=c5 pitch_keycenter=a4
<region> lovel=1 hivel=64 sample=piano soft.wav
<region> lovel=65 hivel=127 sample=piano loud.wav

<group>
<region> key=46 group=1 off_by=2 sample=hat_open.wav
<region> key=42 group=2 sample=hat_closed.wav
"#;
    let sfz_path = scratch.path("kit.sfz");
    fs::write(&sfz_path, sfz_text).unwrap();

    let inst = SfzInstrument::from_file(&sfz_path).unwrap();
    assert_eq!(inst.regions.len(), 4);
    let summary = inst.summary();
    assert_eq!(summary.format, "sfz");
    assert_eq!(summary.region_count, 4);
    assert_eq!(summary.key_low, Some(42));
    assert_eq!(summary.key_high, Some(72));

    // With the decoder that dawsu! uses.
    let render = |notes: &[SamplerNote]| {
        let load = |path: &Path| {
            let clip = dawsu_audio::decode(path)?;
            Ok(Arc::new(SamplerClip { samples: clip.samples.clone(), channels: clip.channels as u16, sample_rate: clip.sample_rate }))
        };
        inst.render_notes_with(notes, 48_000, load).unwrap()
    };

    // Velocity layer selection: loud note is substantially louder than soft note.
    let soft_audio = render(&[SamplerNote { start_ms: 0.0, duration_ms: 100.0, pitch: 69, velocity: 50 }]);
    let loud_audio = render(&[SamplerNote { start_ms: 0.0, duration_ms: 100.0, pitch: 69, velocity: 120 }]);
    let peak = |buf: &[f32]| buf.iter().fold(0.0_f32, |m, &s| m.max(s.abs()));
    assert!(peak(&soft_audio.samples) > 0.01);
    assert!(peak(&loud_audio.samples) > peak(&soft_audio.samples) * 3.0);

    // Choke group: open hat at 0 ms (400 ms duration) is choked by closed hat at 80 ms.
    let unchoked = render(&[SamplerNote { start_ms: 0.0, duration_ms: 400.0, pitch: 46, velocity: 100 }]);
    let choked = render(&[
        SamplerNote { start_ms: 0.0, duration_ms: 400.0, pitch: 46, velocity: 100 },
        SamplerNote { start_ms: 80.0, duration_ms: 40.0, pitch: 42, velocity: 100 },
    ]);
    assert!(peak(&choked.samples[..3_000 * 2]) > 0.1, "open hat must sound before choke");
    assert!(
        choked.samples.len() * 2 < unchoked.samples.len(),
        "choked take ({}) must end well before unchoked open hat ({})",
        choked.samples.len(),
        unchoked.samples.len()
    );
}

/// Windows signs in to the computer that a path names, and anyone can have made an `.sfz`.
#[cfg(windows)]
#[test]
fn a_sample_in_the_network_is_not_looked_up() {
    let scratch = Scratch::new("sfz-network");
    fs::write(scratch.path("far.wav"), b"far").unwrap();
    // On this computer, but it starts like every path into the network, so it shows whether anyone looks there.
    let far = format!(r"\\.\{}", scratch.path("far.wav").display());
    assert!(Path::new(&far).is_file());
    let kit = scratch.path("kit");
    let sample = |text: &str| SfzInstrument::parse(text, &kit, "Kit").unwrap().regions.remove(0).sample_path;
    let (folder, name) = far.rsplit_once('\\').unwrap();
    for text in [
        format!("<region> sample={far}"),
        format!("<control> default_path={folder}\n<region> sample={name}"),
        format!("<control> default_path={folder}\\\n<region> sample={name}"),
        format!("<control> default_path=\\\n<region> sample={}", &far[1..]),
    ] {
        let found = sample(&text);
        assert!(!found.to_string_lossy().replace('\\', "/").starts_with("//"), "{text}: {}", found.display());
    }
    let found = sample(r"<region> sample=\\dawsu-no-such-server\share\far.wav");
    assert_eq!(found, kit.join("dawsu-no-such-server").join("share").join("far.wav"));
    // A full path on a drive still plays.
    assert!(sample(&format!("<region> sample={}", scratch.path("far.wav").display())).is_file());
}

#[test]
fn soft_clip_passes_below_knee_and_saturates_smoothly_above_095() {
    assert_eq!(soft_clip_sample(0.5), 0.5);
    assert_eq!(soft_clip_sample(-0.95), -0.95);
    let over = soft_clip_sample(1.2);
    let extreme = soft_clip_sample(3.0);
    assert!(over > 0.95 && over < 1.0, "over={over}");
    assert!(extreme > over && extreme <= 1.0, "extreme={extreme}");
    assert_eq!(soft_clip_sample(-1.2), -over);
    assert_eq!(soft_clip_sample(f32::NAN), 0.0);
}

#[test]
fn an_octave_out_of_range_is_no_note() {
    assert_eq!(parse_sfz_note("c4"), Some(60));
    assert_eq!(parse_sfz_note("c2147483647"), None);
    assert_eq!(parse_sfz_note("c-2147483648"), None);
}

#[test]
fn an_sfz_names_each_missing_sample_once() {
    let scratch = Scratch::new("sfz-missing");
    fs::write(scratch.path("here.wav"), b"here").unwrap();
    let text = "<region> key=60 sample=here.wav\n<region> key=61 sample=soft\\a.wav\n<region> key=62 sample=soft\\a.wav\n<region> key=63 sample=b.wav\n";
    let missing = |text: &str| SfzInstrument::parse(text, scratch.dir(), "Piano").unwrap().missing_samples;
    assert_eq!(missing(text), ["soft\\a.wav", "b.wav"]);
    assert!(missing("<region> key=60 sample=here.wav\n<region> key=61 sample=*silence\n").is_empty());
}

#[test]
fn the_last_frame_of_a_loop_leads_into_its_first() {
    let clip = SamplerClip { samples: vec![0.0, 0.0, 0.2, 0.0, 0.0, 0.6, -1.0, -1.0], channels: 1, sample_rate: 48_000 };
    let mut out = vec![0.0; 16 * 2];
    let params =
        VoiceParams { start_frame: 0, end_frame: 16, pitch_ratio: 0.5, gain: 1.0, pan: 0.0, attack_frames: 0, release_frames: 0, loop_range: Some((2, 6)) };
    mix_voice_into_stereo(&mut out, 48_000, &clip, params);
    // Half a sample per frame: frame 11 is at 5.5, between 0.6 and 0.2.
    assert!((out[11 * 2] - 0.4).abs() < 1e-4, "{}", out[11 * 2]);
}

/// Does the held tone click where its loop starts again, at each whole second?
#[test]
#[ignore = "listening test: makes sound files, checks nothing"]
fn listen_sfz_loop() {
    let dir = PathBuf::from(std::env::var_os("DAWSU_LISTEN").unwrap()).join("loop");
    fs::create_dir_all(&dir).unwrap();
    let rate = 48_000;
    let frames = 8 * rate;
    // Half-speed playback puts one interpolated frame across each loop boundary.
    let period = sine_stereo(440.0, rate as u32, rate / 2, 0.18);
    let mut reference = Vec::new();
    for name in ["reference", "new", "broken"] {
        let mut samples = if name == "reference" { period.repeat(9) } else { period.clone() };
        samples.extend([0.95, 0.95]);
        let clip = SamplerClip { samples, channels: 2, sample_rate: rate as u32 };
        let params = VoiceParams {
            start_frame: 0,
            end_frame: frames - 2400,
            pitch_ratio: 0.5,
            gain: 1.0,
            pan: 0.0,
            attack_frames: 480,
            release_frames: 2400,
            loop_range: (name != "reference").then_some((0, rate / 2)),
        };
        let mut out = vec![0.0; frames * 2];
        mix_voice_into_stereo(&mut out, rate as u32, &clip, params);
        if name == "reference" {
            reference = out.clone();
        } else if name == "broken" {
            // Old interpolation at n - 0.5 reads the loud frame past the loop.
            let old = (period[period.len() - 2] + clip.samples[period.len()]) * 0.5;
            for second in 1..8 {
                let i = (second * rate - 1) * 2;
                out[i..i + 2].fill(old);
            }
            let seam = (4 * rate - 1) * 2;
            assert!((out[seam] - reference[seam]).abs() > 0.4);
        }
        write_wav_i16(&dir.join(format!("{name}.wav")), &out, rate as u32, None).unwrap();
    }
}
