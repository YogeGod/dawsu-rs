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
