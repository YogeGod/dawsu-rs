use super::super::lanes::{MASK_LANES, hits_and_lanes_of};
use super::*;
use dawsu_hitsounding::{Decompiled, decompile};

/// Red line at 0 with 500 ms beats; a slider of 100 px lasts 500 ms at 1.0x and SV 1.
fn sounds(events: &str, objects: &str) -> DiffSounds {
    with_lines("0,500,4,1,0,100,1,0", events, objects)
}

fn with_lines(lines: &str, events: &str, objects: &str) -> DiffSounds {
    let text = format!(
        "osu file format v14\n[General]\nMode:0\nSampleSet:Normal\n[Metadata]\nVersion:Hard\n[Difficulty]\nSliderMultiplier:1\nSliderTickRate:1\n[Events]\n{events}\n[TimingPoints]\n{lines}\n[HitObjects]\n{objects}\n"
    );
    let file = OsuFile::read(text.into_bytes()).file;
    let Decompiled::Done(h) = decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!("osu!standard decompiles") };
    DiffSounds::of(&h, &file, hits_and_lanes_of(&h).1)
}

fn names(s: &DiffSounds) -> Vec<String> {
    s.lanes.iter().map(crate::lane_name).collect()
}

#[test]
fn hitsounds_are_counted_up_to_the_last_one() {
    let s = sounds("", "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,1,0:0:0:0:");
    assert_eq!((s.hitsounds, s.last_hitsound_ms), (0, None));
    assert_eq!(names(&s), ["normal-hitnormal"]);
    // The clap sounds first, so it is slot 0's neighbour; the drum whistle comes last.
    let s = sounds("", "256,192,1000,1,8,0:0:0:0:\n256,192,2000,1,0,2:0:0:0:\n256,192,3000,1,2,0:3:0:0:");
    assert_eq!(names(&s), ["normal-hitnormal", "normal-hitclap", "soft-hitnormal", "drum-hitwhistle"]);
    assert_eq!((s.hitsounds, s.last_hitsound_ms), (2, Some(3000.0)));
    // Number 1 is the map's default sample set; number 14 was picked for this hit.
    let s = sounds("", "256,192,1000,1,0,3:0:1:0:\n256,192,2000,1,0,3:0:14:0:\n256,192,3000,1,0,3:0:0:0:");
    assert_eq!((s.hitsounds, s.last_hitsound_ms), (1, Some(2000.0)));
    assert!(names(&s).contains(&"drum-hitnormal14".to_string()), "{:?}", s.lanes);
    let s = sounds("", "256,192,1000,1,0,0:0:0:70:kick.wav\n256,192,2000,1,0,0:0:0:0:");
    assert_eq!((s.hitsounds, s.last_hitsound_ms), (1, Some(1000.0)));
    assert!(names(&s).contains(&"kick.wav".to_string()), "{:?}", s.lanes);
    for (what, events, objects, want) in [
        ("a clap on the repeat", "", "0,0,1000,2,0,L|100:0,2,100,0|8|0,0:0|0:0|0:0,0:0:0:0:", (1, Some(1500.0))),
        ("a finish on the tail", "", "0,0,1000,2,0,L|100:0,1,100,0|4,0:0|0:0,0:0:0:0:", (1, Some(1500.0))),
        // The object's own whistle with plain edges is the slide whistle only.
        ("a slider whistle sounds until the slider ends", "", "0,0,1000,2,2,L|100:0,1,100,0|0,0:0|0:0,0:0:0:0:", (1, Some(1500.0))),
        ("a storyboard sample", "Sample,4000,0,\"crash.wav\",80", "256,192,1000,1,8,0:0:0:0:", (2, Some(4000.0))),
    ] {
        let s = sounds(events, objects);
        assert_eq!((s.hitsounds, s.last_hitsound_ms), want, "{what}");
    }
    // More sounds than there are slots.
    let objects: Vec<String> = (0..70).map(|i| format!("256,192,{},1,0,0:0:0:70:s{i:02}.wav", 1000 + i * 100)).collect();
    let s = sounds("", &objects.join("\n"));
    assert_eq!(s.lanes.len(), MASK_LANES);
    assert_eq!(s.hitsounds, 70);
}

/// Review of PR 333: a map with only plain hits whose timing line has number 69 was "Done".
#[test]
fn the_number_of_the_timing_line_is_no_hitsound() {
    let plain = "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n256,192,3000,1,0,0:0:0:0:";
    for number in [2, 14, 69] {
        let s = with_lines(&format!("0,500,4,2,{number},100,1,0"), "", plain);
        assert_eq!((s.hitsounds, s.last_hitsound_ms), (0, None), "number {number}");
    }
    // A part with another number was chosen; so is one hit's own number, and a clap.
    let s = with_lines("0,500,4,2,2,100,1,0\n2900,-100,4,2,3,100,0,0", "", plain);
    assert_eq!((s.hitsounds, s.last_hitsound_ms), (1, Some(3000.0)));
    let s = with_lines("0,500,4,2,2,100,1,0", "", &format!("{plain}\n256,192,4000,1,8,0:0:0:0:\n256,192,5000,1,0,0:0:0:0:"));
    assert_eq!((s.hitsounds, s.last_hitsound_ms), (1, Some(4000.0)));
    // As many hits of two numbers: the lower one is the usual one.
    let s = with_lines("0,500,4,2,2,100,1,0\n1900,-100,4,2,5,100,0,0", "", "256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:");
    assert_eq!((s.hitsounds, s.last_hitsound_ms), (1, Some(2000.0)));
}
