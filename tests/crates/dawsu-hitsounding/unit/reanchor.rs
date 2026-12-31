use super::*;
use crate::test_hits::{dec, skin as hit};
use crate::{Placement, compile};
use dawsu_foundation::{Hitsound, SampleSet};
use dawsu_osu_format::OsuFile;

fn make_file(objects: &str) -> OsuFile {
    let raw = format!(
        "osu file format v14\r\n\r\n[General]\r\nSampleSet: Normal\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n{objects}"
    );
    OsuFile::read(raw.into_bytes()).file
}

fn old_match(source: &[Moment], target: &[Moment]) -> Vec<Option<usize>> {
    let mut used = vec![false; target.len()];
    let mut matches = Vec::new();
    for moment in source {
        let kind = place_kind(moment.place);
        let best = target
            .iter()
            .enumerate()
            .filter(|(index, other)| kind != PlaceKind::NoObject && !used[*index] && place_kind(other.place) == kind)
            .map(|(index, other)| (index, (other.time.ms() - moment.time.ms()).abs()))
            .filter(|(_, delta)| *delta <= REANCHOR_TIME_TOLERANCE_MS)
            .min_by(|(ia, da), (ib, db)| da.total_cmp(db).then_with(|| ia.cmp(ib)))
            .map(|(index, _)| index);
        if let Some(index) = best {
            used[index] = true;
        }
        matches.push(best);
    }
    matches
}

fn circles(times: &[f64]) -> Vec<Moment> {
    let id = match dec(&make_file("256,192,1000,1,0,0:0:0:0:\r\n")).moments()[0].place() {
        Place::Circle(id) => id,
        other => panic!("expected circle, got {other:?}"),
    };
    times.iter().map(|time| Moment::decoded(SongTime::from_ms(*time), Place::Circle(id), 70, BTreeSet::new())).collect()
}

#[test]
fn the_matcher_finds_the_same_pairs_as_the_loop_it_replaces() {
    // Repeatable numbers: a plain linear congruential generator.
    let mut seed = 7_u64;
    let mut next = |below: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % below
    };
    for _ in 0..200 {
        let mut map = |spread: u64| {
            let mut objects = String::new();
            for _ in 0..40 {
                let time = 1000 + next(spread);
                match next(4) {
                    0 => objects.push_str(&format!("100,192,{time},2,0,L|240:192,2,70\r\n")),
                    1 => objects.push_str(&format!("256,192,{time},12,0,{},0:0:0:0:\r\n", time + 40)),
                    _ => objects.push_str(&format!("256,192,{time},1,0,0:0:0:0:\r\n")),
                }
            }
            dec(&make_file(&objects))
        };
        let (mut a, b) = (map(60), map(60));
        a.add_moment(SongTime::from_ms(1010.), 70);
        assert_eq!(match_moments(a.moments(), b.moments()), old_match(a.moments(), b.moments()));
    }
    // Between two milliseconds, right at the tolerance, and times that are no number.
    let a = circles(&[1000., 1000.4, 1001.2, 2000., 3000., f64::NAN, 4000.]);
    let b = circles(&[1001., 999.5, 1000.5, 2001., 3001.0000001, f64::NAN, 3999., 4001.]);
    assert_eq!(match_moments(&a, &b), old_match(&a, &b));
}

#[test]
fn a_moment_is_found_once_and_of_two_equally_near_the_first_wins() {
    assert_eq!(match_moments(&circles(&[1000., 1000., 1000.]), &circles(&[1001., 999.])), [Some(0), Some(1), None]);
    let except = BTreeSet::from([0]);
    assert_eq!(match_moments_except(&circles(&[1000.]), &circles(&[1000., 1001.]), &except), [Some(1)]);
}

/// One [`Reanchor`] takes over what two states share, and gives what a new one gives.
#[test]
fn many_states_move_like_each_one_alone() {
    let objects = "256,192,1000,1,0,0:0:0:0:\r\n100,192,2000,2,0,L|240:192,1,140\r\n256,192,3000,1,0,0:0:0:0:\r\n";
    let clap = hit(SampleSet::Normal, Hitsound::Clap);
    let mut states = vec![dec(&make_file(objects))];
    let mut step = |edit: &dyn Fn(&mut Hitsounds)| {
        let mut next = states.last().unwrap().clone();
        edit(&mut next);
        states.push(next);
    };
    step(&|h| h.add_hit(MomentId(0), clap.clone()));
    step(&|h| h.set_body_set(0, SampleSet::Drum));
    step(&|h| {
        let id = h.add_moment(SongTime::from_ms(1500.), 70);
        h.add_hit(id, clap.clone());
    });
    step(&|h| h.set_body_whistle(0, true));
    step(&|h| h.set_volume(MomentId(3), 40));
    let incoming = dec(&make_file(&format!("256,192,500,1,0,0:0:0:0:\r\n{}", objects.replace("3000,1,0", "3500,1,2"))));
    let mut together = Reanchor::new(&incoming);
    for state in &states {
        let (mut one, mut alone) = (state.clone(), state.clone());
        assert_eq!(together.apply(&mut one), Reanchor::new(&incoming).apply(&mut alone));
        assert_eq!(one, alone);
        assert_eq!(one.moments().len(), state.moments().len() + 2, "500 and 3500 are new");
    }
    let (mut first, mut second) = (states[0].clone(), states[1].clone());
    together.apply(&mut first);
    together.apply(&mut second);
    assert!(!first.moment(MomentId(0)).shares_allocation(second.moment(MomentId(0))), "another hit");
    assert!(first.moment(MomentId(1)).shares_allocation(second.moment(MomentId(1))), "the same hit is kept once");
}

/// A map with the circles 1000 and 3000, where the one at 3000 was made for loose hits.
fn on_own_circle(times: &[f64], step: i64) -> Hitsounds {
    let clap = hit(SampleSet::Normal, Hitsound::Clap);
    let mut hits = dec(&make_file("100,192,1000,1,0,0:0:0:0:\r\n"));
    for time in times {
        let id = hits.add_moment(SongTime::from_ms(*time), 70);
        hits.add_hit(id, clap.clone());
    }
    let file = make_file(&format!("100,192,1000,1,0,0:0:0:0:\r\n256,192,{},1,8,0:0:0:0:\r\n", 3000 + step));
    let incoming = dec(&file);
    let own = BTreeMap::from([(3000, OwnCircle { moment: 1, step, stands_for: None })]);
    Reanchor::new(&incoming).with_own_circles(&file, own).apply(&mut hits);
    hits
}

#[test]
fn one_loose_hit_goes_onto_the_circle_that_was_made_for_it() {
    for step in [0, 10] {
        let hits = on_own_circle(&[3000.25], step);
        assert_eq!(hits.moments().len(), 2, "no second circle");
        assert!(matches!(hits.moments()[1].place(), Place::Circle(_)));
        assert_eq!(hits.moments()[1].time().ms(), 3000.25 + step as f64);
        assert_eq!(hits.moments()[1].hits().collect::<Vec<_>>(), [&hit(SampleSet::Normal, Hitsound::Clap)]);
    }
}

#[test]
fn an_own_circle_without_one_loose_hit_is_there_without_hits() {
    let cases: [&[f64]; 2] = [&[], &[3000., 3000.25]];
    for times in cases {
        let hits = on_own_circle(times, 0);
        assert_eq!(hits.moments().len(), 2 + times.len());
        let circle = hits.moments().last().unwrap();
        assert!(matches!(circle.place(), Place::Circle(_)) && circle.hits().next().is_none() && circle.is_changed());
        let loose: Vec<_> = hits.moments().iter().filter(|m| m.place() == Place::NoObject).map(|m| m.time().ms()).collect();
        assert_eq!(loose, times);
    }
}

#[test]
fn saved_hits_go_with_their_object_and_unsaved_ones_stay() {
    let saved = dec(&make_file("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n"));
    let mut hits = saved.clone();
    hits.add_hit(MomentId(1), hit(SampleSet::Normal, Hitsound::Clap));
    let incoming = dec(&make_file("256,192,1010,1,0,0:0:0:0:\r\n256,192,2010,1,0,0:0:0:0:\r\n"));
    // The step before the last Save: neither hit is as saved.
    let mut older = saved.clone();
    older.set_volume(MomentId(0), 30);
    older.set_volume(MomentId(1), 30);
    let staying = HashSet::from([hits.moment(MomentId(1)).place()]);
    let mut reanchor = Reanchor::new(&incoming).dropping(&saved, staying);
    reanchor.apply(&mut hits);
    reanchor.apply(&mut older);
    assert!(hits.moments()[..2].iter().all(|m| m.place() == Place::NoObject));
    assert_eq!(hits.moments().iter().map(|m| m.hits().count()).collect::<Vec<_>>(), [0, 2, 1, 1]);
    assert_eq!(older.moments().iter().map(|m| m.hits().count()).collect::<Vec<_>>(), [0, 1, 1, 1]);
}

#[test]
fn reanchor_remaps_object_ids_after_insertion_and_preserves_unsaved_hits() {
    let base_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n");
    let mut local = dec(&base_file);
    let clap = hit(SampleSet::Normal, Hitsound::Clap);
    // Unsaved local edit on the 2000 ms circle (MomentId 1).
    local.add_hit(MomentId(1), clap.clone());
    let old_id_2000 = match local.moment(MomentId(1)).place() {
        Place::Circle(id) => id,
        other => panic!("expected circle, got {other:?}"),
    };

    // Insert a brand-new circle at 500 ms BEFORE both existing circles, shifting LineIds!
    let incoming_file = make_file("256,192,500,1,0,0:0:0:0:\r\n256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n");
    let incoming = dec(&incoming_file);
    let expected_id_2000 = match incoming.moments()[2].place() {
        Place::Circle(id) => id,
        other => panic!("expected circle, got {other:?}"),
    };
    assert_ne!(old_id_2000, expected_id_2000, "inserted line must shift ObjectId");

    let report = Reanchor::new(&incoming).apply(&mut local);
    assert_eq!(report.remapped_moments, 2);
    assert_eq!(report.added_moments, 1);
    assert_eq!(report.orphaned_moments, 0);

    // MomentId(1) keeps its index, gets the new ObjectId, and preserves the unsaved clap!
    assert_eq!(local.moment(MomentId(1)).place(), Place::Circle(expected_id_2000));
    assert!(local.moment(MomentId(1)).has_hit(&clap));
    assert!(local.moment(MomentId(1)).is_changed());

    // Compiling the reanchored Hitsounds onto `incoming_file` succeeds with zero LineRefused!
    let compiled = compile(&incoming_file, &local, Placement::GreenLines, &|| false, &mut |_, _| {});
    let crate::Compiled::Done { file: out_file, problems } = compiled else {
        panic!("compile cancelled");
    };
    assert!(problems.is_empty(), "expected clean compile after reanchor, got {problems:?}");
    let round_trip = dec(&out_file);
    assert!(round_trip.moments()[2].has_hit(&clap));
}

/// A line that osu! adds shifts every object id by one. Each hit still plays from its own side.
#[test]
fn reanchor_keeps_each_hit_on_the_side_of_its_object() {
    let objects = "0,192,1000,1,0,0:0:0:0:\r\n512,192,2000,1,0,0:0:0:0:\r\n256,192,3000,1,0,0:0:0:0:\r\n";
    let mut local = dec(&make_file(objects));
    let sides = |hits: &Hitsounds| {
        let cues = crate::cue_list(hits, &[], &[]);
        cues.iter().map(|cue| (cue.time().ms(), cue.sides())).collect::<Vec<_>>()
    };
    let expected = [(1000.0, [1.0, 0.6]), (2000.0, [0.6, 1.0]), (3000.0, [1.0, 1.0])];
    assert_eq!(sides(&local), expected);
    Reanchor::new(&dec(&make_file(&format!("256,192,500,1,0,0:0:0:0:\r\n{objects}")))).apply(&mut local);
    assert_eq!(sides(&local)[1..], expected);
}

#[test]
fn reanchor_converts_deleted_object_to_no_object_and_preserves_unsaved_hits() {
    let base_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n256,192,2000,1,0,0:0:0:0:\r\n");
    let mut local = dec(&base_file);
    let whistle = hit(SampleSet::Soft, Hitsound::Whistle);
    local.add_hit(MomentId(1), whistle.clone());

    // Attach a sound-set placement on MomentId(0) to prove MomentId indices stay valid.
    let pid = local.place_sound_set(MomentId(0), "set-a", "digest-1", 80, &[("m1".into(), hit(SampleSet::Normal, Hitsound::Finish), 80)]);
    assert!(pid.is_some());

    // Delete the 2000 ms circle on disk.
    let incoming_file = make_file("256,192,1000,1,0,0:0:0:0:\r\n");
    let incoming = dec(&incoming_file);

    let report = Reanchor::new(&incoming).apply(&mut local);
    assert_eq!(report.remapped_moments, 1);
    assert_eq!(report.orphaned_moments, 1);
    assert_eq!(local.moment(MomentId(1)).place(), Place::NoObject);
    assert!(local.moment(MomentId(1)).has_hit(&whistle));
    assert!(local.moment(MomentId(1)).is_changed());
    assert_eq!(local.placements().len(), 1);
    assert_eq!(local.placements()[0].moment, MomentId(0));
}

#[test]
fn reanchor_remaps_slider_body_and_preserves_unsaved_body_edits() {
    let base_file = make_file("100,192,1000,2,0,L|240:192,1,140\r\n");
    let mut local = dec(&base_file);
    assert_eq!(local.bodies().len(), 1);
    local.set_body_set(0, SampleSet::Drum);
    local.set_body_whistle(0, true);
    assert!(local.bodies()[0].is_changed());

    // Insert a circle before the slider so the slider's ObjectId shifts.
    let incoming_file = make_file("256,192,500,1,0,0:0:0:0:\r\n100,192,1000,2,0,L|240:192,1,140\r\n");
    let incoming = dec(&incoming_file);
    let new_slider_obj = incoming.bodies()[0].object();
    assert_ne!(local.bodies()[0].object(), new_slider_obj);

    let report = Reanchor::new(&incoming).apply(&mut local);
    assert_eq!(report.remapped_bodies, 1);
    assert_eq!(local.bodies().len(), 1);
    assert_eq!(local.bodies()[0].object(), new_slider_obj);
    assert_eq!(local.bodies()[0].set(), Some(SampleSet::Drum));
    assert!(local.bodies()[0].whistle());
    assert!(local.bodies()[0].is_changed());
}

#[test]
fn a_hit_put_where_osu_deleted_one_has_no_old_strength() {
    let mut hits = dec(&make_file("256,192,1000,1,0,0:0:0:0:\r\n"));
    let clap = hit(SampleSet::Normal, Hitsound::Clap);
    hits.add_hit(MomentId(0), clap.clone());
    assert!(hits.set_strike(MomentId(0), &clap, crate::model::DrumStrike { velocity: 68, row_id: None }));
    hits.clear_moment_hits(MomentId(0));
    hits.add_hit(MomentId(0), clap.clone());
    assert_eq!(hits.moment(MomentId(0)).strike(&clap), None);
}
