//! Which lane a drum row's key names, for numbered samples.

use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, Sound};
use dawsu_hitsounding::drums::lane_for_key;
use dawsu_hitsounding::rules::read_sample_file_name;
use dawsu_hitsounding::{Lane, LaneSource};

fn skin(set: SampleSet, sound: Hitsound, index: u32) -> Lane {
    Lane { identity: SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }, source: LaneSource::Skin }
}

fn file(name: &str) -> Lane {
    Lane { identity: read_sample_file_name(name).unwrap(), source: LaneSource::File(name.into()) }
}

#[test]
fn a_row_on_a_numbered_sample_keeps_its_lane_when_the_file_arrives() {
    let lanes = vec![skin(SampleSet::Drum, Hitsound::Normal, 0), file("drum-hitnormal.wav"), file("drum-hitnormal2.ogg"), file("drum-hitnormal11.wav")];
    for (key, lane) in [
        ("Skin|drum-hitnormal", Some(0)),
        ("Skin|drum-hitnormal1", Some(1)),
        ("Skin|drum-hitnormal2", Some(2)),
        ("Skin|drum-hitnormal11", Some(3)),
        ("Skin|drum-hitnormal3", None),
        ("Skin|drum-hitclap1", None),
    ] {
        assert_eq!(lane_for_key(key, &lanes), lane, "{key}");
    }
    assert_eq!(lane_for_key("Skin|drum-hitnormal1", &lanes[..1]), None, "the skin's sound is not index 1");
}
