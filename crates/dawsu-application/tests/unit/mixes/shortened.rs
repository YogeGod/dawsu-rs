use super::*;

#[test]
fn review406_shortened_single_and_layered_waves_keep_exact_pcm_at_padding_boundary() {
    for count in [1, 2] {
        let cues = (0..count)
            .map(|_| ScheduledSound {
                at_ms: 0.,
                end_ms: None,
                gain: 0.5,
                clip: Arc::new(AudioClip { samples: vec![0.25; 244], channels: 2, sample_rate: 48_000 }),
                strip_id: 0,
                shape: Default::default(),
            })
            .collect();
        let bytes = wave(cues, &|| false).unwrap().bytes;
        // 122 stereo frames leave a four-byte deficit. An empty chunk still needs eight bytes.
        assert_eq!(&bytes[1020..], b"JUNK\0\0\0\0");
        let decoded = dawsu_audio::decode_bytes_bounded(bytes, Some("wav"), 1024).unwrap();
        assert_eq!((decoded.channels, decoded.sample_rate, decoded.samples.len()), (2, 48_000, 244));
        assert!((decoded.samples[0] - 0.125 * count as f32).abs() < 1e-5);
    }
}
