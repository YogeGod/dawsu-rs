use super::*;

/// Circles that HS mode made, in a map without other objects.
fn circles(times: impl IntoIterator<Item = i64>) -> Vec<Point> {
    times.into_iter().enumerate().map(|(object, time)| Point { time: time as f64, object, key: Key::Circle }).collect()
}

fn hit(time: f64, volume: i32) -> Point {
    Point { time, object: 0, key: Key::Hit(None, vec![("Standard|soft-hitclap2.wav".into(), volume)]) }
}

/// The ends of sliders that all sound alike, each with the number of its slider.
fn ends(sliders: impl IntoIterator<Item = (usize, i64)>) -> Vec<Point> {
    let key = Key::Hit(Some(1), vec![("Skin|normal-hitnormal".into(), 70)]);
    sliders.into_iter().map(|(object, time)| Point { time: time as f64, object, key: key.clone() }).collect()
}

/// 250 circles in a rhythm that does not repeat.
fn rhythm() -> Vec<i64> {
    (0..250).map(|n| n * 250 + (n * n) % 7 * 31).collect()
}

#[test]
fn many_circles_agree_on_one_step() {
    let recorded = circles(rhythm());
    for by in [6, -6, 1, 1500] {
        assert_eq!(step(&recorded, &circles(rhythm().iter().map(|time| time + by))), by, "{by} ms");
    }
    assert_eq!(step(&recorded, &recorded), 0);
    // The same in a steady rhythm, where a step to the next circle has nearly as many votes.
    let steady: Vec<_> = (0..250).map(|n| n * 250).collect();
    for by in [6, -6] {
        assert_eq!(step(&circles(steady.clone()), &circles(steady.iter().map(|time| time + by))), by, "{by} ms");
    }
}

#[test]
fn a_step_needs_three_votes_and_more_than_half_and_a_tie_goes_to_the_smallest() {
    let moved = |times: &[i64], by: i64| circles(times.iter().map(|time| time + by));
    assert_eq!(step(&circles([0, 1000]), &circles([6, 1006])), 0, "two votes");
    assert_eq!(step(&circles([0, 1000, 2100]), &circles([6, 1006, 2106])), 6);
    assert_eq!(step(&circles([0, 1000, 2100, 3300, 4700, 5900]), &circles([6, 1006, 2106])), 0, "half is not more than half");
    let times = [0, 1000, 2100, 3300];
    for (steps, wins) in [([5, -10], 5), ([-5, 10], -5), ([8, -8], -8)] {
        let mut now = [moved(&times, steps[0]), moved(&times, steps[1])].concat();
        // New objects before them: the numbers say nothing.
        now.iter_mut().for_each(|point| point.object += 10);
        assert_eq!(step(&circles(times), &now), wins, "{steps:?}");
    }
    assert_eq!(step(&circles([0, 1000, 2100, 3300]), &[moved(&[0, 1000], 0), moved(&times, 40)].concat()), 0, "half did not move");
    // Two circles stacked at one time are no second vote.
    assert_eq!(step(&circles([0, 1000]), &circles([6, 6, 1006, 1006])), 0);
    assert_eq!(step(&[], &circles([1])), 0);
}

/// Alike sliders end every second from 1.5 s on. This is the hard case: each hit has alike ones
/// at every distance.
fn steady(sliders: impl IntoIterator<Item = usize>, by: i64, added_before: usize) -> Vec<Point> {
    ends(sliders.into_iter().map(|n| (n + added_before, 1500 + 1000 * n as i64 + by)))
}

#[test]
fn a_new_offset_in_a_steady_rhythm_is_only_believed_when_nothing_else_fits_as_well() {
    for (by, added_before, sure) in [
        (6, 0, 6),
        (-20, 0, -20),
        (300, 0, 300),
        (700, 0, 700),
        (-700, 0, -700),
        (1006, 0, 1006),
        // The numbers now say one slider earlier, which fits all hits but the first.
        (6, 1, 6),
        (-20, 1, -20),
        (300, 1, 0),
        (700, 1, 0),
    ] {
        assert_eq!(step(&steady(0..14, 0, 0), &steady(0..14, by, added_before)), sure, "all recorded: {by} ms, {added_before} added");
    }
    // Between the recorded sliders are others that sound the same.
    let some = steady([1, 3, 5, 7, 9], 0, 0);
    for (by, added_before, sure) in [(6, 0, 6), (6, 1, 0), (300, 0, 0), (300, 1, 0), (700, 0, 0), (700, 1, 0), (1006, 0, 0)] {
        assert_eq!(step(&some, &steady(0..14, by, added_before)), sure, "some recorded: {by} ms, {added_before} added");
    }
    // A small step stays sure when osu! also changed one of them.
    let mut now = steady(0..14, 6, 0);
    now[5].key = Key::Circle;
    assert_eq!(step(&some, &now), 6);
}

#[test]
fn a_new_offset_is_followed_past_new_objects_in_a_rhythm_that_does_not_repeat() {
    let recorded = circles(rhythm());
    let moved = |by: i64, added_before: usize| -> Vec<Point> {
        circles(rhythm()).into_iter().map(|point| Point { time: point.time + by as f64, object: point.object + added_before, ..point }).collect()
    };
    assert_eq!(step(&recorded, &moved(6, 3)), 6);
    assert_eq!(step(&recorded, &moved(700, 0)), 700);
    assert_eq!(step(&recorded, &moved(700, 3)), 0, "a big step needs the numbers");
    let half_way: Vec<_> = moved(700, 0).into_iter().map(|point| Point { object: point.object + usize::from(point.object > 150), ..point }).collect();
    assert_eq!(step(&recorded, &half_way), 700, "most objects have their number");
}

/// 200 circles in the rhythm of a song: one, two, five, two and one half beats apart.
fn song() -> Vec<i64> {
    let gaps = [250, 500, 1250, 500, 250].into_iter().cycle();
    gaps.scan(1000, |next, gap| Some(std::mem::replace(next, *next + gap))).take(200).collect()
}

#[test]
fn a_later_part_that_moved_is_followed_and_the_rest_is_found_where_it_was() {
    let recorded = circles(song());
    // Moved by whole beats, most circles play where another one played before.
    for (from, by) in [(0, 500), (0, -500), (40, 10), (120, 10), (120, -10), (120, 300), (120, 500), (190, 500)] {
        let now = circles(song().into_iter().enumerate().map(|(n, time)| if n < from { time } else { time + by }));
        assert_eq!(step(&recorded, &now), by, "from circle {from} by {by} ms");
        assert!(matched(&recorded, &now, by).into_iter().eq((0..200).map(Some)), "from circle {from} by {by} ms");
    }
    // The same with one circle on every half beat, as in many hitsound difficulties.
    let steady = |by: i64| circles((0..200).map(|n| 250 * n + if n < 120 { 0 } else { by }));
    for by in [10, 62, 255, 300] {
        assert_eq!(step(&steady(0), &steady(by)), by);
        assert!(matched(&steady(0), &steady(by), by).into_iter().eq((0..200).map(Some)), "{by} ms");
    }
}

#[test]
fn hits_that_stayed_are_found_when_a_few_moved_and_the_objects_behind_those_got_other_numbers() {
    let layered = |n: usize| Key::Hit(None, vec![(format!("Standard|soft-hitclap{}.wav", n + 30), 70)]);
    let recorded: Vec<_> = (0..12).map(|n| Point { time: 1000. * n as f64, object: n, key: layered(n) }).collect();
    let by = |n: usize| if (3..6).contains(&n) { 100. } else { 0. };
    let hits =
        |numbers: fn(usize) -> usize| recorded.iter().enumerate().map(move |(n, hit)| Point { time: hit.time + by(n), object: numbers(n), ..hit.clone() });
    // osu! deleted the one behind the three it moved, or added one there.
    let deleted: Vec<_> = hits(|n| n - usize::from(n > 6)).enumerate().filter(|(n, _)| *n != 6).map(|(_, hit)| hit).collect();
    let mut added: Vec<_> = hits(|n| n + usize::from(n > 5)).collect();
    added.insert(6, Point { time: 5500., object: 6, key: Key::Circle });
    assert_eq!((step(&recorded, &deleted), step(&recorded, &added)), (100, 100));
    let found = |now: &[Point]| matched(&recorded, now, 100).into_iter().map(|found| found.map(|found| now[found].key.clone())).collect::<Vec<_>>();
    let all = |but: Option<usize>| (0..12).map(|n| (Some(n) != but).then(|| layered(n))).collect::<Vec<_>>();
    assert_eq!(found(&deleted), all(Some(6)));
    assert_eq!(found(&added), all(None));
}

#[test]
fn a_short_and_a_long_move_that_both_fit_are_not_told_apart_by_alike_hits() {
    let recorded = steady([3, 5, 7, 9], 0, 0);
    // A long one ends 6 ms behind the next slider, or a slider was added before a short one.
    // One of the recorded hits changed as well.
    for (by, added_before) in [(1006, 0), (6, 1)] {
        let mut now = steady(0..14, by, added_before);
        now[9].key = Key::Hit(Some(1), vec![("Skin|normal-hitfinish".into(), 70)]);
        assert_eq!(step(&recorded, &now), 0, "{by} ms, {added_before} added");
    }
}

#[test]
fn alike_hits_further_on_are_no_move_when_osu_changed_or_deleted_the_recorded_ones() {
    let recorded = steady([1, 3, 5], 0, 0);
    let layered = [hit(20_000., 70), hit(21_300., 60)];
    // Another sound on all three or on two. The object before them is still there, or it is not
    // and the next slider has the number of the changed one.
    for changed in [&[1, 3, 5][..], &[1, 3]] {
        for deleted in [0, 1] {
            let mut now = steady(0..7, 0, 0);
            changed.iter().for_each(|n| now[*n].key = Key::Hit(Some(1), vec![("Skin|normal-hitfinish".into(), 70)]));
            let now: Vec<_> = now.into_iter().skip(deleted).map(|point| Point { object: point.object - deleted, ..point }).collect();
            assert_eq!(step(&recorded, &now), 0, "{changed:?}, {deleted} deleted");
            // Two layered hits that did not change say nothing else.
            assert_eq!(step(&[&recorded[..], &layered].concat(), &[&now[..], &layered].concat()), 0, "{changed:?}, {deleted} deleted");
        }
    }
    // The part they were in is gone, and the next one is the same, in this rhythm and in another.
    assert_eq!(step(&recorded, &steady(0..7, 7000, 0)), 0);
    let part = [(1, 2500), (3, 4100), (5, 6500)];
    assert_eq!(step(&ends(part), &ends(part.map(|(object, time)| (object, time + 7000)))), 0);
}

#[test]
fn circles_of_the_mapper_are_not_taken_for_deleted_ones_of_dawsu() {
    // dawsu!'s four circles come before the mapper's, and osu! deleted three of them.
    assert_eq!(step(&circles([1000, 1500, 2000, 2500]), &circles([2500, 3000, 3500, 4000, 4500])), 0);
    // They take turns, and osu! deleted three of dawsu!'s five.
    let all = circles((0..10).map(|n| 1000 + 500 * n));
    let made: Vec<_> = all.iter().step_by(2).cloned().collect();
    let left = all.iter().map(|point| point.time as i64).filter(|time| ![1000, 3000, 5000].contains(time));
    assert_eq!(step(&made, &circles(left)), 0);
}

#[test]
fn a_hit_is_matched_only_when_nothing_else_could_be_it() {
    let recorded = [hit(1000., 70), hit(2466.67, 70)];
    assert_eq!(matched(&recorded, &[hit(1000., 70), hit(2467.3, 70)], 0), [Some(0), Some(1)], "osu! rounds a slider's length");
    assert_eq!(matched(&recorded, &[hit(1000., 71), hit(2468., 70)], 0), [None, None], "another volume, another time");
    let another = Point { object: 5, ..hit(1000., 70) };
    assert_eq!(matched(&recorded, &[hit(1006., 70), another, hit(2472.67, 70)], 6), [Some(0), Some(2)]);
    assert_eq!(matched(&recorded[..1], &[hit(1000., 70), hit(1000., 70)], 0), [None], "one recorded, two there");
    let twice = [hit(1000., 70), hit(1000., 70)];
    assert_eq!(matched(&twice, &twice, 0), [Some(0), Some(1)], "as many as were recorded, in the order of the file");
    assert_eq!(matched(&twice, &twice[..1], 0), [None, None], "one of two is gone");
    assert_eq!(matched(&[hit(1000., 70), hit(1002., 70)], &[hit(1001., 70)], 0), [None, None], "both want the same one");
}
