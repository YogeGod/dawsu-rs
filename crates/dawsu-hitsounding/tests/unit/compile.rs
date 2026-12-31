use super::*;
use crate::MomentId;
use crate::test_hits::dec;
use dawsu_foundation::CustomIndex;

fn map(version: u32) -> OsuFile {
    let raw = format!(
        "osu file format v{version}\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,1,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n"
    );
    OsuFile::read(raw.into_bytes()).file
}

/// Puts every hit of the first moment on custom index 0.
fn first_moment_to_index_0(h: &mut Hitsounds) {
    let hits: Vec<SampleIdentity> = h.moments()[0].hits().cloned().collect();
    for hit in hits {
        h.remove_hit(MomentId(0), &hit);
        if let SampleIdentity::Standard { set, sound, .. } = hit {
            h.add_hit(MomentId(0), SampleIdentity::Standard { set, sound, index: CustomIndex::new(0) });
        }
    }
}

/// Green lines placed for a pre-v5 target sit at the object's raw file time: compile passes
/// `self.offset` (24 ms before v5) into the green-line helpers and takes it off again.
#[test]
fn green_lines_on_a_pre_v5_target_sit_at_the_raw_object_time() {
    for (version, offset) in [(14, 0.0), (4, 24.0)] {
        let file = map(version);
        let mut h = dec(&file);
        assert_eq!(h.moments()[0].time().ms(), 1000.0 + offset, "v{version} moments are lazer time");
        // The red line plays custom index 1; index 0 on the first circle needs a green line.
        first_moment_to_index_0(&mut h);
        let index_of = |h: &Hitsounds, k: usize| -> Vec<u32> {
            h.moments()[k]
                .hits()
                .filter_map(|s| match s {
                    SampleIdentity::Standard { index, .. } => Some(index.get()),
                    SampleIdentity::File(_) => None,
                })
                .collect()
        };
        assert_eq!(index_of(&h, 0), [0], "v{version}");
        let Compiled::Done { file: out, problems } = compile(&file, &h, Placement::GreenLines, &|| false, &mut |_, _| {}) else { panic!("cancelled") };
        assert!(problems.is_empty(), "v{version}: {problems:?}");
        let greens: Vec<f64> = out.timing_points().into_iter().filter(|t| !t.uninherited()).map(|t| t.time()).collect();
        assert_eq!(greens.first(), Some(&1000.0), "v{version}: on the circle's raw time: {greens:?}");
        assert!(greens.iter().all(|t| t.fract() == 0.0 && (1000.0..=2000.0).contains(t)), "v{version}: raw times, no offset left in: {greens:?}");
        let back = dec(&out);
        assert_eq!(index_of(&back, 0), [0], "v{version}: the first circle plays index 0");
        assert_eq!(index_of(&back, 1), [1], "v{version}: the next circle keeps index 1");
    }
}

/// The slider velocity, meter and effects copied into dawsu!'s green lines come from the lines
/// in force at their lazer time. A mapper's kiai line 10 ms after the circle is within the
/// 24 ms pre-v5 offset, so passing the wrong offset to the helpers would copy its kiai and
/// velocity into the lines placed before it.
#[test]
fn green_lines_on_a_pre_v5_target_copy_the_line_in_force_not_a_later_mapper_line() {
    for version in [14, 4] {
        let raw = format!(
            "osu file format v{version}\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,1,70,1,0\r\n1010,-50,4,1,1,70,0,1\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n"
        );
        let file = OsuFile::read(raw.into_bytes()).file;
        let mut h = dec(&file);
        first_moment_to_index_0(&mut h);
        let Compiled::Done { file: out, problems } = compile(&file, &h, Placement::GreenLines, &|| false, &mut |_, _| {}) else { panic!("cancelled") };
        assert!(problems.is_empty(), "v{version}: {problems:?}");
        let ours: Vec<_> = out.timing_points().into_iter().filter(|t| !t.uninherited() && t.time() >= 1000.0 && t.time() < 1010.0).collect();
        assert_eq!(ours.len(), 1, "v{version}: one line on the circle (mapper line at 1010 already resets before 2000)");
        for line in &ours {
            assert_eq!(line.beat_length(), -100.0, "v{version} at {}: velocity of the red line", line.time());
            assert_eq!(line.effects(), Some(0), "v{version} at {}: no kiai yet", line.time());
        }
    }
}

/// `mix_reason` names a reason exactly when `native` asks for a mix, for each rule.
#[test]
fn mix_reason_agrees_with_native() {
    let std = |set, sound, index| SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) };
    type Case = (Vec<(SampleIdentity, i32)>, Option<MixReason>);
    let cases: Vec<Case> = vec![
        (vec![(SampleIdentity::File("x.wav".into()), 70), (std(SampleSet::Soft, Hitsound::Clap, 1), 70)], Some(MixReason::OtherSound)),
        (vec![(std(SampleSet::Normal, Hitsound::Normal, 3), 70), (std(SampleSet::Soft, Hitsound::Clap, 3), 70)], None),
        (vec![(std(SampleSet::Normal, Hitsound::Normal, 3), 70), (std(SampleSet::Soft, Hitsound::Clap, 3), 40)], Some(MixReason::VolumesDiffer)),
        (
            vec![
                (std(SampleSet::Normal, Hitsound::Normal, 3), 70),
                (std(SampleSet::Soft, Hitsound::Clap, 3), 70),
                (std(SampleSet::Drum, Hitsound::Whistle, 3), 70),
            ],
            Some(MixReason::AdditionsDiffer),
        ),
        (vec![(std(SampleSet::Soft, Hitsound::Clap, 1), 70)], Some(MixReason::NoHitnormal)),
        (vec![(std(SampleSet::Normal, Hitsound::Normal, 3), 70), (std(SampleSet::Soft, Hitsound::Clap, 1), 70)], Some(MixReason::IndexesDiffer)),
        (vec![(std(SampleSet::Normal, Hitsound::Normal, 3), 70), (std(SampleSet::Soft, Hitsound::Normal, 1), 70)], Some(MixReason::OtherSound)),
    ];
    for (layers, reason) in cases {
        let mut h = dec(&map(14));
        let old: Vec<SampleIdentity> = h.moments()[0].hits().cloned().collect();
        for hit in &old {
            h.remove_hit(MomentId(0), hit);
        }
        for (lane, volume) in &layers {
            h.add_hit_with_volume(MomentId(0), lane.clone(), *volume);
        }
        assert_eq!(mix_reason(&layers), reason, "{layers:?}");
        assert_eq!(native(&h.moments()[0]).is_err(), reason.is_some(), "{layers:?}");
    }
}
