use super::*;
use crate::compile_for_save;
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, SongTime, Sound};
use dawsu_hitsounding::{Decompiled, decompile};

const MAP: &str = "osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n100,100,2000,2,0,L|200:100,1,140\r\n";
/// Under a timing line with custom index 2, a circle cannot ask for the skin's index 0 on its
/// own line: that needs a green line of its own.
const INDEXED: &str =
    "osu file format v14\r\n\r\n[General]\r\nSampleSet: Soft\r\n\r\n[TimingPoints]\r\n0,500,4,2,2,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";
/// [`INDEXED`] with a green line at 3005 ms, where a circle at 3000 ms is read: it has no room for a green line of
/// its own before it (ADR 0042 point 4), so index 0 there is left out.
const CROWDED_INDEXED: &str = "osu file format v14\r\n\r\n[General]\r\nSampleSet: Soft\r\n\r\n[TimingPoints]\r\n0,500,4,2,2,70,1,0\r\n3005,-100,4,2,2,70,0,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n";
/// [`MAP`] with a green line at 2005 ms, at the slider head's and body's lookups: a body
/// volume has no room for its green line.
const CROWDED_HEAD: &str = "osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n2005,-100,4,1,0,70,0,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:0:0:\r\n100,100,2000,2,0,L|200:100,1,140\r\n";

fn read(text: &str) -> OsuFile {
    OsuFile::read(text.as_bytes().to_vec()).file
}

fn dec(file: &OsuFile) -> Hitsounds {
    match decompile(file, &["voice.wav".to_string()], &|| false, &mut |_, _| {}) {
        Decompiled::Done(hits) => hits,
        _ => panic!("decompile"),
    }
}

fn skin(set: SampleSet, sound: Hitsound) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) }
}

fn node(hits: &Hitsounds, node: usize) -> MomentId {
    MomentId(hits.moments().iter().position(|m| matches!(m.place(), Place::SliderNode { node: n, .. } if n == node)).unwrap())
}

fn roll(base: &OsuFile, drawn: &Hitsounds, written: &Hitsounds, hs: bool) -> Rolled {
    let inputs = Inputs { base, drawn, written, hs, owned: &BTreeSet::new(), loose_in_project: true, roll_back: true };
    let rolled = compile_with_roll_back(&inputs, &|_| false, &mut |pass, _, _| Ok(Ok(pass.out.clone())), &|| false, &mut |_, _| {}).unwrap();
    // C3: the final compile input reproduces the written bytes on its own.
    let (again, problems, _) = compile_for_save(base, &rolled.effective, hs, &BTreeSet::new(), true, &|| false, &mut |_, _| {}).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(again.to_bytes(), rolled.out.to_bytes());
    rolled
}

fn slider_line(file: &OsuFile) -> String {
    file.lines().map(|line| String::from_utf8_lossy(line.content()).into_owned()).find(|line| line.starts_with("100,100,2000,")).unwrap()
}

#[test]
fn an_unwritable_slider_node_is_left_out_and_the_rest_is_written() {
    let base = read(MAP);
    let opened = dec(&base);
    let mut drawn = opened.clone();
    let tail = node(&drawn, 1);
    drawn.add_hit(tail, skin(SampleSet::Soft, Hitsound::Clap));
    drawn.add_hit(tail, skin(SampleSet::Drum, Hitsound::Clap));
    drawn.add_hit(MomentId(0), skin(SampleSet::Normal, Hitsound::Finish));
    let rolled = roll(&base, &drawn, &opened, true);
    assert_eq!(rolled.rounds, 2);
    assert_eq!(slider_line(&rolled.out), slider_line(&base));
    assert!(rolled.out.to_bytes() != base.to_bytes(), "the circle's finish is written");
    let [left] = &rolled.left_out[..] else { panic!("{:?}", rolled.left_out) };
    assert_eq!(left.part, Part::Moment(drawn.moment(tail).place()));
    assert!(matches!(left.problem.kind, ProblemKind::NeedsSampleMix(_)));
    assert_eq!(held(&drawn, &base, left.part), Some(left.held.clone()));
    assert!(!rolled.effective.moment(tail).is_changed());
}

#[test]
fn a_node_written_before_keeps_its_last_written_fields() {
    let base = read(MAP);
    let mut written = dec(&base);
    let tail = node(&written, 1);
    written.add_hit(tail, skin(SampleSet::Soft, Hitsound::Clap));
    let first = roll(&base, &written, &dec(&base), true);
    assert!(first.left_out.is_empty());
    let mut drawn = written.clone();
    drawn.add_hit(tail, skin(SampleSet::Drum, Hitsound::Clap));
    let second = roll(&base, &drawn, &first.effective, true);
    assert_eq!(second.left_out.len(), 1);
    assert_eq!(slider_line(&second.out), slider_line(&first.out));
    assert_ne!(slider_line(&second.out), slider_line(&base));
}

#[test]
fn an_hs_group_under_an_indexed_line_gets_its_circle_and_a_green_line() {
    // The red line carries custom index 2, so a skin sound (index 0) needs a green line of its
    // own; HS-mode Save adds it rather than leaving the group out (Yoge 2026-11-28).
    let base = read(INDEXED);
    let opened = dec(&base);
    let mut drawn = opened.clone();
    let loose = drawn.add_moment(SongTime::from_ms(3000.0), 80);
    drawn.add_hit(loose, skin(SampleSet::Soft, Hitsound::Normal));
    drawn.add_hit(loose, skin(SampleSet::Soft, Hitsound::Clap));
    let rolled = roll(&base, &drawn, &opened, true);
    assert!(rolled.left_out.is_empty(), "{:?}", rolled.left_out);
    assert_eq!(rolled.out.hit_objects().len(), 2, "one new circle for the group");
    assert_eq!(rolled.circles.len(), 1);
    let text = String::from_utf8(rolled.out.to_bytes()).unwrap();
    assert!(text.contains("256,192,3000,1,"), "{text}");
    // The line gives index 0 at the circle's timestamp; as the last object, no +6 ms restore is needed.
    assert!(text.contains("3000,-100,4,2,0,70,0,0\r\n") && !text.contains("3006,"), "{text}");
}

#[test]
fn a_body_volume_in_hs_mode_is_written_with_one_green_line_pair() {
    let base = read(MAP);
    let opened = dec(&base);
    let mut drawn = opened.clone();
    drawn.set_body_volume(0, 40);
    let rolled = roll(&base, &drawn, &opened, true);
    assert!(rolled.left_out.is_empty(), "{:?}", rolled.left_out);
    let green = rolled.out.timing_points().iter().filter(|tp| !tp.uninherited()).count();
    assert_eq!(green, 2, "the body's line and the line that gives 70% back");
}

#[test]
fn an_hs_group_written_before_keeps_its_one_circle() {
    let base = read(CROWDED_INDEXED);
    let opened = dec(&base);
    let mut written = opened.clone();
    let loose = written.add_moment(SongTime::from_ms(3000.0), 80);
    written.add_hit(loose, SampleIdentity::File("voice.wav".into()));
    let first = roll(&base, &written, &opened, true);
    assert!(first.left_out.is_empty());
    assert_eq!(first.out.hit_objects().len(), 2);
    let mut drawn = written.clone();
    drawn.add_hit(loose, skin(SampleSet::Soft, Hitsound::Clap));
    let second = roll(&base, &drawn, &first.effective, true);
    assert_eq!(second.out.to_bytes(), first.out.to_bytes());
    assert_eq!(second.circles.keys().copied().collect::<Vec<_>>(), [3000]);
    let [left] = &second.left_out[..] else { panic!("{:?}", second.left_out) };
    assert_eq!(left.part, Part::Group(3000));
}

#[test]
fn a_body_volume_in_hs_mode_rolls_back_the_body_then_its_head() {
    let base = read(CROWDED_HEAD);
    let opened = dec(&base);
    let mut drawn = opened.clone();
    drawn.set_body_volume(0, 40);
    let rolled = roll(&base, &drawn, &opened, true);
    assert_eq!(rolled.out.to_bytes(), base.to_bytes());
    assert_eq!(rolled.rounds, 3);
    let parts: Vec<_> = rolled.left_out.iter().map(|entry| entry.part).collect();
    let head = drawn.moment(node(&drawn, 0)).place();
    assert!(parts.contains(&Part::Body(drawn.bodies()[0].object())) && parts.contains(&Part::Moment(head)), "{parts:?}");
}

#[test]
fn without_roll_back_the_problems_refuse_and_nothing_changes() {
    let base = read(MAP);
    let opened = dec(&base);
    let mut drawn = opened.clone();
    let tail = node(&drawn, 1);
    drawn.add_hit(tail, skin(SampleSet::Soft, Hitsound::Clap));
    drawn.add_hit(tail, skin(SampleSet::Drum, Hitsound::Clap));
    let inputs = Inputs { base: &base, drawn: &drawn, written: &opened, hs: true, owned: &BTreeSet::new(), loose_in_project: false, roll_back: false };
    let rolled = compile_with_roll_back(&inputs, &|_| false, &mut |pass, _, _| Ok(Ok(pass.out.clone())), &|| false, &mut |_, _| {}).unwrap();
    assert_eq!(rolled.refused.len(), 1);
    assert!(rolled.left_out.is_empty());
    assert_eq!(rolled.effective, drawn);
}
