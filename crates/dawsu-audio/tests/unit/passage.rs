use super::*;
#[test]
fn mapper_28_offset_shared_sample_tail_cut_pan_and_boundary() {
    for rate in [44100, 48000, 96000] {
        let mut song = AudioClip { samples: vec![0.; rate as usize], channels: 1, sample_rate: rate };
        song.samples[rate as usize / 8] = 0.75;
        let clip = Arc::new(AudioClip { samples: vec![1.; rate as usize], channels: 1, sample_rate: rate });
        let cue = |at_ms| ScheduledSound {
            clip: clip.clone(),
            at_ms,
            end_ms: None,
            gain: 0.5,
            shape: crate::Shape { sides: [1., 0.5], cut_ms: None, choke_frames: None },
            strip_id: 0,
        };
        let mut earlier = cue(60.);
        earlier.shape.cut_ms = Some(120.);
        let passage =
            Passage { song: Some(Arc::new(song)), offset_ms: -25., song_gain: 0.5, hits_gain: 0.5, sounds: vec![earlier, cue(100.), cue(140.)], selected: 1 };
        let [hit, song, other] = passage.render(&AtomicBool::new(false)).unwrap();
        assert_eq!(hit.samples.len(), rate as usize * 2 / 25);
        assert_eq!(&hit.samples[..2], &[0.25, 0.125]);
        // 125 ms is frame 5512.5 at 44.1 kHz. The mono impulse is halfway
        // between its peak and the following silence at that rate.
        let expected = if rate == 44100 { 0.1875 } else { 0.375 };
        assert_eq!(&song.samples[..2], &[expected; 2]);
        assert_eq!(&other.samples[..2], &[0.25, 0.125]);
        assert!(other.samples[rate as usize / 25..].iter().all(|&x| x == 0.));
        assert!(passage.render(&AtomicBool::new(true)).is_none());
    }
}
