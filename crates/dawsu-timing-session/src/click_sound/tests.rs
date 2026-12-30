use super::*;

#[test]
fn setup_round_trip_and_bounds() {
    assert!(ClickSetup::default().is_default());
    assert_eq!(ClickSlot::default().volume, 100);
    for kit in ClickKit::ALL {
        let mut setup = ClickSetup::preset(kit);
        assert_eq!(setup.preset_kit(), Some(kit));
        assert_eq!(setup.is_default(), kit == ClickKit::Classic);
        setup.slots[2].volume = 0;
        setup.slots[0].pitch = -12;
        setup.slots[3].pitch = 12;
        assert_eq!(setup.preset_kit(), None);
        setup.validate().unwrap();
        assert_eq!(serde_json::from_str::<ClickSetup>(&serde_json::to_string(&setup).unwrap()).unwrap(), setup);
        setup.slots[1].volume = 101;
        assert!(setup.validate().is_err());
        setup.slots[1].volume = 100;
        for pitch in [-13, 13] {
            setup.slots[1].pitch = pitch;
            assert!(setup.validate().is_err());
        }
    }
}

#[test]
fn classic_matches_original_at_every_frame() {
    for (level, hz) in [(1, 800.), (2, 1100.), (3, 1400.), (4, 1760.)] {
        let clip = sample(ClickSlot::default(), level);
        assert_eq!(clip.samples.len(), 960);
        for (i, &v) in clip.samples.iter().enumerate() {
            let t = i as f32 / 48000.;
            assert_eq!(v, 0.55 * (std::f32::consts::TAU * hz * t).cos() * (-280. * t).exp() * (1. - t * 50.));
        }
    }
}

#[test]
fn distinct_repeatable_hits_with_no_preroll_or_hard_cut() {
    let mut voices: Vec<Arc<AudioClip>> = vec![];
    for kit in ClickKit::ALL {
        for level in 1..=4 {
            let slot = ClickSlot { kit, ..Default::default() };
            let neutral = sample(slot, level);
            assert!(voices.iter().all(|other| other.samples != neutral.samples));
            assert_eq!(sample(ClickSlot { volume: 0, ..slot }, level).samples, neutral.samples);
            for pitch in [-12, 0, 12] {
                let clip = sample(ClickSlot { pitch, ..slot }, level);
                assert_eq!((clip.channels, clip.sample_rate), (1, 48000));
                let s = &clip.samples;
                assert!((96..=7680).contains(&s.len()));
                assert!(s.iter().all(|v| v.abs() <= 0.55));
                assert!(s[..48].iter().any(|v| v.abs() > 0.01));
                assert!(s.last().unwrap().abs() < 0.00001);
                if kit != ClickKit::Classic {
                    assert!(s.iter().sum::<f32>().abs() / (s.len() as f32) < 1e-5);
                }
                if pitch != 0 {
                    assert_ne!(s, &neutral.samples);
                }
            }
            voices.push(neutral);
        }
    }
    assert_eq!(voices.len(), 60);
}
