//! A single hit ends at an exact frame. No resampling, zero-crossing snap or mastering.
use dawsu_audio::AudioClip;

pub fn cut(source: &AudioClip, frames: usize) -> Result<AudioClip, String> {
    let rate = source.sample_rate;
    let channels = source.channels;
    let fade = (rate as usize * 12 + 500) / 1000;
    if !(1..=2).contains(&channels)
        || !(8000..=48000).contains(&rate)
        || frames < fade
        || frames > rate as usize * 30
        || frames >= source.samples.len() / channels
    {
        return Err("Choose an end at least 12 ms in, before the end of a mono or stereo sample (8–48 kHz).".into());
    }
    Ok(shorten(source, frames))
}

/// A later trigger never extends a sample or fades one that finished naturally.
pub fn cut_for_trigger(original: &AudioClip, after_ms: f64) -> Result<AudioClip, String> {
    if original.channels == 0
        || original.sample_rate == 0
        || !original.samples.len().is_multiple_of(original.channels)
        || !after_ms.is_finite()
        || after_ms < 0.
    {
        return Err("Invalid sample format or trigger time.".into());
    }
    let frames = dawsu_audio::choke::frames(after_ms, original.sample_rate);
    if frames >= original.samples.len() / original.channels {
        return Ok(original.clone());
    }
    Ok(shorten(original, frames))
}

fn shorten(source: &AudioClip, frames: usize) -> AudioClip {
    let channels = source.channels;
    let rate = source.sample_rate;
    let mut samples = source.samples[..frames * channels].to_vec();
    for (i, frame) in samples.chunks_exact_mut(channels).enumerate() {
        let gain = dawsu_audio::choke::gain(i, frames, rate);
        for value in frame {
            *value = if value.is_finite() { *value * gain } else { 0. };
        }
    }
    AudioClip { samples, channels, sample_rate: rate }
}
#[cfg(test)]
mod choke_tests {
    use super::*;
    use dawsu_audio::choke;

    #[test]
    fn choke_frame_boundaries_and_channels() {
        let clip = AudioClip { samples: [0.25, -0.5, 1.].repeat(441), channels: 3, sample_rate: 44100 };
        assert_eq!(choke::frames(1., 44100), 44);
        assert!(cut_for_trigger(&clip, 0.01).unwrap().samples.is_empty());
        assert_eq!(cut_for_trigger(&clip, 0.03).unwrap().samples, [0.; 3]);
        for ms in [10., 15.] {
            assert_eq!(cut_for_trigger(&clip, ms).unwrap().samples, clip.samples);
        }
        let cut = cut_for_trigger(&clip, 5.).unwrap();
        assert_eq!((cut.channels, cut.sample_rate, cut.samples.len()), (3, 44100, 660));
        assert_eq!(&cut.samples[..3], &clip.samples[..3]);
        assert_eq!(&cut.samples[657..], &[0.; 3]);
        assert_eq!(cut.samples[300], 0.25 * (119. / 219.));
        assert!(super::cut(&clip, 220).is_err());
        assert_eq!(choke::gain(0, 0, 48000), 0.);
        assert_eq!(choke::gain(0, 1, 48000), 0.);
        assert_eq!(choke::gain(480, 1056, 48000), 1.);
        assert_eq!(choke::gain(481, 1056, 48000), 574. / 575.);
    }
}
