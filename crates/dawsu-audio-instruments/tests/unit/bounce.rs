use super::*;
use dawsu_test_support::Scratch;

#[test]
fn trims_silence_tail_preserving_leading_and_middle_quiet() {
    let stereo = [
        0.0, 0.0, // leading silence kept
        0.5, -0.5, // loud frame
        0.0, 0.0, // quiet gap kept
        0.02, 0.0, // last loud frame
        0.0001, -0.0001, // tail trimmed
        0.0, 0.0, // tail trimmed
    ];
    let trimmed = trim_silence_tail(&stereo, 0.001);
    assert_eq!(trimmed.len(), 8);
    assert_eq!(trimmed[6], 0.02);
}

#[test]
fn wav_i16_header_and_decode_round_trip() {
    let samples = vec![0.5f32, -0.5, 1.5, -1.5, 0.00001, 0.0];
    let bytes = encode_wav_i16(&samples, 48_000, Some(0.001));
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), FORMAT_PCM);
    assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 2);
    assert_eq!(u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]), 48_000);
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 16);
    assert_eq!(u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]), 8);

    let scratch = Scratch::new("bounce-i16");
    let path = scratch.path("bounce.wav");
    assert_eq!(write_wav_i16(&path, &samples, 48_000, Some(0.001)).unwrap(), 2);
    let decoded = dawsu_audio::decode(&path).unwrap();
    assert_eq!(decoded.channels, 2);
    assert_eq!(decoded.sample_rate, 48_000);
    assert_eq!(decoded.samples.len(), 4);
    let expected = [0.5f32, -0.5, 1.0, -1.0];
    for (got, exp) in decoded.samples.iter().zip(&expected) {
        assert!((got - exp).abs() < 1e-3, "got {got}, expected {exp}");
    }
}

// A note the instrument doesn't map renders silence; trimming it to nothing wrote a WAV with no
// frames, which the decoder refuses, and that aborted the whole kit bounce preview.
#[test]
fn trim_and_fade_tail_keeps_one_silent_frame_of_a_silent_render() {
    assert_eq!(trim_and_fade_tail(&[0.0; 400], 0.001, 48_000, 5.0), vec![0.0, 0.0]);
    assert!(trim_and_fade_tail(&[], 0.001, 48_000, 5.0).is_empty());
}

#[test]
fn trim_and_fade_tail_ramps_smoothly_to_zero_and_zero_ms_is_bit_identical() {
    let rate = 48_000u32;
    let frames = 2400; // 50 ms stereo sine at 0.5 amplitude + 200 trailing zero frames
    let mut stereo = Vec::with_capacity((frames + 200) * 2);
    for i in 0..frames {
        let v = (2.0 * std::f32::consts::PI * 220.0 * i as f32 / rate as f32).sin() * 0.5;
        stereo.push(v);
        stereo.push(v);
    }
    stereo.resize((frames + 200) * 2, 0.0);

    let bypassed = trim_and_fade_tail(&stereo, 0.001, rate, 0.0);
    assert_eq!(bypassed.as_slice(), trim_silence_tail(&stereo, 0.001));

    let faded = trim_and_fade_tail(&stereo, 0.001, rate, 3.0);
    assert_eq!(faded.len(), bypassed.len());
    let tail_start = (faded.len() / 2) - 144;
    // Untouched before fade window.
    assert_eq!(faded[(tail_start - 1) * 2], bypassed[(tail_start - 1) * 2]);
    // Starts at gain 1.0, ends at exact 0.0 with no step discontinuity.
    assert_eq!(faded[tail_start * 2], bypassed[tail_start * 2]);
    assert!(faded[faded.len() - 2].abs() < 1e-6);
    assert!(faded[faded.len() - 1].abs() < 1e-6);
}

#[test]
fn relative_tail_threshold_scales_with_peak_and_preserves_quiet_tails() {
    let ratio = 1e-3_f32;
    let floor = 1e-4_f32;
    assert_eq!(relative_tail_threshold(&[1.0, -1.0], ratio, floor), ratio);
    assert!((relative_tail_threshold(&[0.25, -0.25], ratio, floor) - 2.5e-4).abs() < 1e-7);
    assert_eq!(relative_tail_threshold(&[0.03, -0.03], ratio, floor), floor);
    assert_eq!(relative_tail_threshold(&[0.0, 0.0], ratio, floor), ratio);
    assert_eq!(relative_tail_threshold(&[f32::NAN, f32::INFINITY, 0.25, 0.0], ratio, floor), 2.5e-4);
}
