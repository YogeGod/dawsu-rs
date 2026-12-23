//! How much two difficulties have in common, to find one again that got another file name.

use super::{objects, pairs, same_place};
use crate::lazer::control_points::ControlPoints;
use dawsu_osu_format::OsuFile;
use std::collections::HashMap;

/// By how many ms an object can have moved against the rest of the map and still be the same one.
/// Every rhythm has its hits further apart.
const RETIMED: i64 = 50;

/// How many objects of `old` are in `new`, at the same place on the screen. A new offset of the
/// whole map does not count as a change.
pub fn alike(old: &OsuFile, new: &OsuFile) -> usize {
    let [old, new] = [old, new].map(|file| objects(file, &ControlPoints::from_file(file)));
    let pairs = pairs(&old, &new).into_iter().filter(|(now, was)| same_place(&old[*was], &new[*now]));
    let moved: Vec<i64> = pairs.map(|(now, was)| (new[now].time - old[was].time).round() as i64).collect();
    let mut votes: HashMap<i64, usize> = HashMap::new();
    for by in &moved {
        *votes.entry(*by).or_default() += 1;
    }
    let Some((offset, _)) = votes.into_iter().max_by_key(|(by, votes)| (*votes, -by.abs(), *by)) else { return 0 };
    moved.into_iter().filter(|by| (by - offset).abs() <= RETIMED).count()
}

#[cfg(test)]
mod tests {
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
    fn the_same_objects_are_alike_after_a_new_offset() {
        let old = map(stream(0));
        assert_eq!(alike(&old, &old), 40);
        assert_eq!(alike(&old, &map(stream(12))), 40);
        assert_eq!(alike(&old, &map(stream(0).map(|(time, x)| if time < 2000 { (time, 450) } else { (time, x) }))), 36);
        assert_eq!(alike(&old, &map(std::iter::empty())), 0);
    }

    #[test]
    fn one_rhythm_at_other_places_is_another_difficulty() {
        assert_eq!(alike(&map(stream(0)), &map(stream(0).map(|(time, x)| (time, x + 60)))), 0);
    }

    #[test]
    fn hitsound_circles_need_the_same_times() {
        let centered = |every: i64| map((0..40).map(move |n| (1000 + every * n, 256)));
        assert_eq!(alike(&centered(250), &centered(250)), 40);
        let other = alike(&centered(250), &centered(333));
        assert!(other * 2 < 40, "{other}");
    }
}
