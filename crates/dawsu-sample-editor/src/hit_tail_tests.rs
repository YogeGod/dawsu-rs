use dawsu_audio::AudioClip;

#[test]
fn mapper_03_exact_tail() {
    for rate in [44_100, 48_000] {
        let frames = rate * 320 / 1000;
        let fade = (rate * 12 + 500) / 1000;
        let clip = AudioClip { samples: vec![0.99; rate * 8 / 10 * 2], sample_rate: rate as u32, channels: 2 };
        let cut = super::hit_tail::cut(&clip, frames).unwrap();
        assert_eq!(cut.samples.len(), frames * 2);
        assert_eq!(cut.samples[..(frames - fade) * 2], clip.samples[..(frames - fade) * 2]);
        assert_eq!(&cut.samples[frames * 2 - 2..], &[0., 0.]);
        assert!((cut.samples[(frames - fade / 2) * 2] - 0.495).abs() < 0.004);
        assert!(super::hit_tail::cut(&clip, fade - 1).is_err());
    }
}
