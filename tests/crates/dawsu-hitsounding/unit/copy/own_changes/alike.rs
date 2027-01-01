use super::*;

/// Circles at these times and places.
fn map(objects: impl Iterator<Item = (i64, i64)>) -> OsuFile {
    let circles: String = objects.map(|(time, x)| format!("{x},100,{time},1,0,0:0:0:0:\n")).collect();
    let text = format!("osu file format v14\n\n[General]\nMode: 0\n\n[TimingPoints]\n0,500,4,1,0,70,1,0\n\n[HitObjects]\n{circles}");
    OsuFile::read(text.into_bytes()).file
}

fn stream(offset: i64) -> impl Iterator<Item = (i64, i64)> {
    (0..40).map(move |n| (1000 + 250 * n + offset, 10 + (n * 37) % 400))
}

#[test]
fn a_difficulty_is_known_again_after_a_new_offset_and_never_taken_for_another() {
    let old = map(stream(0));
    assert_eq!(alike(&old, &old), 40);
    assert_eq!(alike(&old, &map(stream(12))), 40);
    assert_eq!(alike(&old, &map(stream(0).map(|(time, x)| if time < 2000 { (time, 450) } else { (time, x) }))), 36);
    assert_eq!(alike(&old, &map(std::iter::empty())), 0);

    // One rhythm at other places is another difficulty.
    assert_eq!(alike(&map(stream(0)), &map(stream(0).map(|(time, x)| (time, x + 60)))), 0);

    // Hitsound circles all sit in the centre, so their times decide.
    let centered = |every: i64| map((0..40).map(move |n| (1000 + every * n, 256)));
    assert_eq!(alike(&centered(250), &centered(250)), 40);
    let other = alike(&centered(250), &centered(333));
    assert!(other * 2 < 40, "{other}");
}
