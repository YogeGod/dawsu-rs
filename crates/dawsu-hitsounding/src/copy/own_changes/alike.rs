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
#[path = "../../../../../tests/crates/dawsu-hitsounding/unit/copy/own_changes/alike.rs"]
mod tests;
