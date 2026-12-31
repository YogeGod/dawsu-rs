use super::*;
use crate::test_hits::std as std_lane;

#[test]
fn refuses_non_mania_beatmaps() {
    for (mode, expected) in [(0, "osu!standard"), (1, "osu!taiko"), (2, "osu!catch")] {
        let osu = format!("osu file format v14\n\n[General]\nMode: {mode}\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n");
        let err = parse_mania_hitsounds_bytes(osu.as_bytes()).unwrap_err();
        assert!(err.contains(expected) && err.contains("Mode: 3"), "unexpected error for mode {mode}: {err}");
    }
}

#[test]
fn parses_standard_custom_index_filenames_holds_and_volumes() {
    let osu = "\
osu file format v14

[General]
AudioFilename: audio.mp3
Mode: 3

[TimingPoints]
0,500,4,2,3,65,1,0
2000,-100,4,3,0,2,0,0

[HitObjects]
64,192,1000,1,0,0:0:0:0:
192,192,1000,1,8,0:1:4:80:
320,192,1000,1,0,0:0:0:55:kick.wav
448,192,2000,128,2,2500:0:0:0:0:
64,192,2000,1,0,0:0:0:0:snare.ogg
";
    let hits = parse_mania_hitsounds_bytes(osu.as_bytes()).expect("valid mania diff");

    // At 1000 ms:
    // - col 1: soft-hitnormal index 3 vol 65 (inherited from timing point at 0 ms)
    // - col 2: normal-hitclap index 4 vol 80 (plus layered soft-hitnormal index 4 vol 80)
    // - col 3: File("kick.wav") vol 55
    assert!(hits.contains(&ImportedManiaHit { time_ms: 1000.0, lane: std_lane(SampleSet::Soft, Hitsound::Normal, 3), volume: 65 }));
    assert!(hits.contains(&ImportedManiaHit { time_ms: 1000.0, lane: std_lane(SampleSet::Normal, Hitsound::Clap, 4), volume: 80 }));
    assert!(hits.contains(&ImportedManiaHit { time_ms: 1000.0, lane: SampleIdentity::File("kick.wav".into()), volume: 55 }));

    // At 2000 ms (timing point volume is 2% -> clamped to 5% floor):
    // - hold note with whistle flag -> drum-hitwhistle index 0 vol 5 (and layered drum-hitnormal vol 5)
    // - custom filename snare.ogg -> File("snare.ogg") vol 5
    assert!(hits.contains(&ImportedManiaHit { time_ms: 2000.0, lane: std_lane(SampleSet::Drum, Hitsound::Whistle, 0), volume: 5 }));
    assert!(hits.contains(&ImportedManiaHit { time_ms: 2000.0, lane: SampleIdentity::File("snare.ogg".into()), volume: 5 }));

    // Sorted by time.
    assert!(hits.windows(2).all(|w| w[0].time_ms <= w[1].time_ms));
}

#[test]
fn deduplicates_same_lane_at_same_time_keeping_louder_volume() {
    let osu = "\
osu file format v14

[General]
Mode: 3

[TimingPoints]
0,500,4,1,0,70,1,0

[HitObjects]
64,192,1500,1,0,0:0:0:40:hihat.wav
192,192,1500,1,0,0:0:0:90:hihat.wav
320,192,500,1,0,0:0:0:60:hihat.wav
";
    let hits = parse_mania_hitsounds_bytes(osu.as_bytes()).expect("valid mania diff");
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].time_ms, 500.0);
    assert_eq!(hits[0].volume, 60);
    assert_eq!(hits[1].time_ms, 1500.0);
    assert_eq!(hits[1].volume, 90);
}
