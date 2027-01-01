//! Play a fill and Rotate accents: only the named hits change, and everything that belongs to
//! them follows through Undo and Redo.

use dawsu_editor_composer::{Composer, FILL_STEP, HitKey, ROTATE_STEP, ReplaceRefusal, VolumeRefusal, rotated};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
use dawsu_hitsounding::{Decompiled, MomentId, decompile, model::DrumStrike};
use dawsu_osu_format::OsuFile;

fn file(name: &str) -> SampleIdentity {
    SampleIdentity::File(name.into())
}
fn snare() -> SampleIdentity {
    file("snare.wav")
}
fn tom() -> SampleIdentity {
    file("tom.wav")
}
fn floor() -> SampleIdentity {
    file("floor.wav")
}
fn crash() -> SampleIdentity {
    file("crash.wav")
}
fn kick() -> SampleIdentity {
    file("kick.wav")
}
fn skin(set: SampleSet, sound: Hitsound) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) }
}

/// A map without objects, whose hits `add` puts in: (time, lane, volume), each on a moment of its own.
fn composer(hits: &[(f64, SampleIdentity, i32)]) -> Composer {
    let osu = OsuFile::read(b"osu file format v14\n\n[TimingPoints]\n0,500,4,1,0,70,1,0\n\n[HitObjects]\n".to_vec()).file;
    let Decompiled::Done(mut model) = decompile(&osu, &[], &|| false, &mut |_, _| {}) else { panic!("decompile") };
    for lane in [snare(), tom(), floor(), crash(), kick()] {
        model.ensure_virtual_lane(&lane);
    }
    for (time, lane, volume) in hits {
        let id = model.add_moment(SongTime::from_ms(*time), 70);
        model.add_hit_with_volume(id, lane.clone(), *volume);
    }
    Composer::new(model)
}
fn key(moment: usize, lane: SampleIdentity) -> HitKey {
    HitKey { moment, lane }
}
fn volume(c: &Composer, moment: usize, lane: &SampleIdentity) -> Option<i32> {
    let moment = &c.hitsounds().moments()[moment];
    moment.has_hit(lane).then(|| moment.hit_volume(lane))
}

const FILL: [(f64, i32); 6] = [(42_000.0, 80), (42_250.0, 55), (42_625.0, 72), (42_875.0, 48), (43_000.0, 66), (43_375.0, 85)];

/// The six snares of the example with a kick under the third, all six selected out of order.
fn six_snares() -> Composer {
    let mut c = composer(&FILL.map(|(time, volume)| (time, snare(), volume)));
    c.history.update_external(|h| h.add_hit_with_volume(MomentId(2), kick(), 90));
    c.selected.replace([4, 0, 5, 2, 1, 3].map(|m| key(m, snare())));
    c
}
fn example() -> Vec<(HitKey, SampleIdentity)> {
    [(0, tom()), (1, tom()), (3, floor()), (4, floor()), (5, crash())].map(|(m, to)| (key(m, snare()), to)).to_vec()
}

#[test]
fn a_fill_changes_only_the_sound_of_its_hits_in_one_step() {
    let mut c = six_snares();
    assert_eq!(c.selection_in_time_order().iter().map(|k| k.moment).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5]);
    let steps = c.history.steps().len();
    assert_eq!(c.replace_hits(&example()), Ok(5));
    let lanes = [tom(), tom(), snare(), floor(), floor(), crash()];
    for (m, ((time, level), lane)) in FILL.iter().zip(&lanes).enumerate() {
        assert_eq!((c.hitsounds().moments()[m].time().ms(), volume(&c, m, lane)), (*time, Some(*level)));
    }
    assert_eq!(volume(&c, 2, &kick()), Some(90));
    assert_eq!(c.hitsounds().moments().iter().map(|m| m.hits().count()).sum::<usize>(), 7);
    assert_eq!(c.history.steps()[steps..], [FILL_STEP]);
    c.undo();
    assert!((0..6).all(|m| volume(&c, m, &snare()) == Some(FILL[m].1)) && !c.dirty());

    {
        let mut c = six_snares();
        c.history.update_external(|h| {
            h.set_hit_color(MomentId(0), &snare(), Some("#102030"));
            h.set_strike(MomentId(0), &snare(), DrumStrike { velocity: 31, row_id: Some("ghost".into()) });
        });
        c.replace_hits(&example()).unwrap();
        let hits = c.hitsounds();
        assert_eq!(hits.hit_color(MomentId(0), &tom()), Some("#102030"), "the color and the velocity stay, the old drum row goes");
        assert_eq!(hits.moments()[0].strike(&tom()), Some(&DrumStrike { velocity: 31, row_id: None }));
        c.undo();
        assert_eq!(c.hitsounds().moments()[0].strike(&snare()).unwrap().row_id.as_deref(), Some("ghost"));
    }

    {
        // Two moments at one time, and one 3 ms later.
        let mut c = composer(&[(1000.0, snare(), 80), (1000.0, snare(), 30), (1003.0, snare(), 50)]);
        c.replace_hits(&[(key(1, snare()), tom())]).unwrap();
        assert_eq!([0, 1, 2].map(|m| volume(&c, m, &snare())), [Some(80), None, Some(50)], "hits close together are never mixed up");
        assert_eq!(volume(&c, 1, &tom()), Some(30), "hits close together are never mixed up");
        c.replace_hits(&[(key(2, snare()), tom())]).unwrap();
        assert_eq!([0, 1, 2].map(|m| volume(&c, m, &tom())), [None, Some(30), Some(50)], "hits close together are never mixed up");
    }

    {
        let mut c = six_snares();
        assert_eq!(c.replace_hits(&[]), Ok(0), "a fill that keeps every sound adds no step");
        assert_eq!(c.replace_hits(&[(key(0, snare()), snare())]), Ok(0), "a fill that keeps every sound adds no step");
        assert!(c.history.steps().is_empty() && !c.dirty(), "a fill that keeps every sound adds no step");
    }
}

#[test]
fn undo_and_redo_keep_the_selection_the_primary_hit_and_the_mutes() {
    let mut c = six_snares();
    c.listen_muted = vec![key(1, snare()), key(2, kick())];
    let (before, muted) = (c.selected.snapshot(), c.listen_muted.clone());
    c.replace_hits(&example()).unwrap();
    let after = (c.selected.snapshot(), c.listen_muted.clone());
    assert_eq!(
        after.0,
        ([(4, floor()), (0, tom()), (5, crash()), (2, snare()), (1, tom()), (3, floor())].map(|(m, l)| key(m, l)).to_vec(), Some(key(4, floor())))
    );
    assert_eq!(after.1, [key(1, tom()), key(2, kick())]);
    for _ in 0..2 {
        let version = c.listen_version;
        c.undo();
        assert_eq!((c.selected.snapshot(), c.listen_muted.clone()), (before.clone(), muted.clone()));
        assert_ne!(c.listen_version, version, "playback has to hear of it");
        c.redo();
        assert_eq!((c.selected.snapshot(), c.listen_muted.clone()), after);
    }

    {
        let mut c = six_snares();
        c.replace_hits(&example()).unwrap();
        c.selected.replace([key(5, crash()), key(2, kick())]);
        c.listen_muted = vec![key(3, floor())];
        c.undo();
        assert_eq!(c.selected.snapshot(), (vec![key(5, snare()), key(2, kick())], Some(key(5, snare()))), "picked after the fill");
        assert_eq!(c.listen_muted, [key(3, snare())], "picked after the fill");
    }

    {
        let mut c = six_snares();
        c.listen_muted = vec![key(0, tom())];
        c.replace_hits(&example()).unwrap();
        assert!(c.listen_muted.is_empty(), "a leftover mute never silences the new hit");
    }

    {
        let mut c = six_snares();
        c.listen_muted = vec![key(4, snare())];
        c.replace_hits(&example()).unwrap();
        c.apply("Change volume", |h| h.set_hit_volume(MomentId(2), &kick(), 40));
        c.history.go_to(0);
        c.follow_fills_after_jump(2, 0);
        assert!(c.selected.contains(&key(4, snare())), "after a jump in the list of edits");
        assert_eq!(c.listen_muted, [key(4, snare())], "after a jump in the list of edits");
        c.history.go_to(2);
        c.follow_fills_after_jump(0, 2);
        assert!(c.selected.contains(&key(4, floor())), "after a jump in the list of edits");
        assert_eq!(c.listen_muted, [key(4, floor())], "after a jump in the list of edits");
    }
}

#[test]
fn undo_follows_the_right_fill_when_steps_were_dropped() {
    let mut c = six_snares();
    c.replace_hits(&example()).unwrap();
    c.undo();
    c.apply("Change volume", |h| h.set_hit_volume(MomentId(2), &kick(), 40));
    c.listen_muted = vec![key(0, snare())];
    c.undo();
    c.redo();
    assert_eq!(c.listen_muted, [key(0, snare())]);
    assert!(c.selected.contains(&key(0, snare())));
    // A second fill takes the place of the first in the history.
    c.undo();
    c.replace_hits(&[(key(0, snare()), crash())]).unwrap();
    assert_eq!(c.listen_muted, [key(0, crash())]);
    c.undo();
    assert_eq!(c.listen_muted, [key(0, snare())]);

    {
        let mut c = six_snares();
        for i in 0..=dawsu_editor::history::MAX_HISTORY_STEPS {
            c.apply("Alternate", |h| h.set_hit_volume(MomentId(2), &kick(), 40 + (i % 2) as i32));
        }
        assert!(c.history.evicted() > 0, "the history is full");
        c.listen_muted = vec![key(0, snare())];
        c.replace_hits(&example()).unwrap();
        c.undo();
        assert_eq!(c.listen_muted, [key(0, snare())], "the history is full");
        c.redo();
        assert_eq!(c.listen_muted, [key(0, tom())], "the history is full");
    }
}

#[test]
fn a_fill_with_one_refused_hit_changes_nothing() {
    let mut c = six_snares();
    c.history.update_external(|h| h.add_hit_with_volume(MomentId(5), crash(), 60));
    c.listen_muted = vec![key(0, snare())];
    let (before, selected, version) = (c.hitsounds().clone(), c.selected.snapshot(), c.history.version());
    assert_eq!(c.replace_hits(&example()), Err((key(5, snare()), ReplaceRefusal::Occupied)));
    assert_eq!((c.hitsounds(), c.selected.snapshot(), c.history.version()), (&before, selected, version));
    assert_eq!(c.listen_muted, [key(0, snare())]);

    {
        let mut c = six_snares();
        let both = [(key(2, snare()), tom()), (key(2, kick()), tom())];
        assert_eq!(c.replace_hits(&both), Err((key(2, kick()), ReplaceRefusal::Occupied)), "two hits of a moment for one lane");
        let after_it_left = [(key(2, snare()), tom()), (key(2, kick()), snare())];
        assert_eq!(c.replace_hits(&after_it_left), Ok(2), "two hits of a moment for one lane");
        assert_eq!((volume(&c, 2, &tom()), volume(&c, 2, &snare())), (Some(72), Some(90)), "two hits of a moment for one lane");
    }

    {
        let mut c = composer(&[(1000.0, kick(), 80)]);
        c.history.update_external(|h| _ = h.place_sound_set(MomentId(0), "set", "one", 100, &[("m".into(), snare(), 70)]).unwrap());
        assert_eq!(c.replace_hits(&[(key(0, snare()), tom())]), Err((key(0, snare()), ReplaceRefusal::Linked)), "a hit of a sound set");
        assert_eq!(c.replace_hits(&[(key(0, kick()), tom())]), Ok(1), "a hit the set does not know changes");
        c.apply("Update kit", |h| {
            let id = h.placements()[0].id;
            assert!(!h.update_placement(id, "two", 100, &[("m".into(), snare(), 60)]), "a hit of a sound set");
        });
        assert_eq!(volume(&c, 0, &tom()), Some(80), "a hit of a sound set");
        assert_eq!(volume(&c, 0, &snare()), Some(60), "a hit of a sound set");
        // The set's own hit was deleted. A new hit on its lane would count as the set's.
        c.apply("Delete hits", |h| h.remove_hit(MomentId(0), &snare()));
        assert_eq!(c.replace_hits(&[(key(0, tom()), snare())]), Err((key(0, tom()), ReplaceRefusal::Linked)), "a hit of a sound set");
    }
}

#[test]
fn protected_hitnormals_and_default_hitsounding_refuse_what_would_change_more() {
    let normal = skin(SampleSet::Normal, Hitsound::Normal);
    let (clap, soft_clap) = (skin(SampleSet::Normal, Hitsound::Clap), skin(SampleSet::Soft, Hitsound::Clap));
    let whistle = skin(SampleSet::Normal, Hitsound::Whistle);
    let mut c = composer(&[(1000.0, normal.clone(), 70)]);
    c.history.update_external(|h| {
        for lane in [&soft_clap, &whistle, &skin(SampleSet::Soft, Hitsound::Whistle)] {
            h.ensure_virtual_lane(lane);
        }
        h.add_hit(MomentId(0), clap.clone());
    });
    c.protect_normals = true;
    assert_eq!(c.check_replacement(&[], &key(0, normal.clone()), &tom()), Err(ReplaceRefusal::Protected));
    c.protect_normals = false;
    c.default_hitsound_mode = true;
    assert_eq!(c.check_replacement(&[], &key(0, normal), &tom()), Err(ReplaceRefusal::DefaultMode), "the clap needs its hitnormal");
    assert_eq!(c.check_replacement(&[], &key(0, clap.clone()), &whistle), Ok(()));
    c.history.update_external(|h| h.add_hit(MomentId(0), whistle.clone()));
    assert_eq!(c.check_replacement(&[], &key(0, clap), &soft_clap), Err(ReplaceRefusal::DefaultMode), "the whistle would change its bank");
}

const HATS: [i32; 8] = [80, 35, 55, 35, 80, 35, 55, 35];

#[test]
fn rotating_changes_only_the_named_volumes_in_one_step() {
    let mut c =
        composer(&HATS.map(|v| (0.0, snare(), v)).iter().zip(0..).map(|((_, l, v), i)| (1000.0 + 125.3 * f64::from(i), l.clone(), *v)).collect::<Vec<_>>());
    c.history.update_external(|h| {
        h.add_hit(MomentId(1), kick());
        h.set_strike(MomentId(2), &snare(), DrumStrike { velocity: 99, row_id: Some("hat".into()) });
        h.set_hit_color(MomentId(2), &snare(), Some("#102030"));
    });
    let target = rotated(&HATS, &[true, false, false, false, false, false, false, false], 1);
    let volumes: Vec<_> = target.iter().enumerate().map(|(m, v)| (key(m, snare()), *v)).collect();
    assert_eq!(c.set_own_volumes(ROTATE_STEP, &volumes), Ok(6), "two of the eight get the volume they had");
    assert_eq!((0..8).map(|m| volume(&c, m, &snare()).unwrap()).collect::<Vec<_>>(), target);
    assert_eq!(volume(&c, 1, &kick()), Some(70));
    let moment = &c.hitsounds().moments()[2];
    assert_eq!((moment.strike(&snare()).unwrap().velocity, moment.hit_color(&snare())), (99, Some("#102030")));
    assert_eq!(c.history.steps(), [ROTATE_STEP]);
    c.undo();
    assert_eq!((0..8).map(|m| volume(&c, m, &snare()).unwrap()).collect::<Vec<_>>(), HATS);
    let same: Vec<_> = HATS.iter().enumerate().map(|(m, v)| (key(m, snare()), *v)).collect();
    let position = c.history.position();
    assert_eq!((c.set_own_volumes(ROTATE_STEP, &same), c.history.position(), c.dirty()), (Ok(0), position, false));

    {
        let pin = |at: &[usize]| (0..8).map(|i| at.contains(&i)).collect::<Vec<_>>();
        let later = rotated(&HATS, &pin(&[0]), 1);
        assert_eq!(later, [80, 35, 35, 55, 35, 80, 35, 55], "accents go round and pinned ones stay");
        assert_eq!(rotated(&later, &pin(&[0]), -1), HATS, "accents go round and pinned ones stay");
        assert_eq!(rotated(&HATS, &pin(&[]), 1), [35, 80, 35, 55, 35, 80, 35, 55], "accents go round and pinned ones stay");
        assert_eq!(rotated(&HATS, &pin(&[0]), 7), HATS, "accents go round and pinned ones stay");
        assert_eq!(rotated(&HATS, &pin(&[0]), -8), rotated(&HATS, &pin(&[0]), -1), "accents go round and pinned ones stay");
        assert_eq!(rotated(&HATS, &pin(&[0, 1, 2, 3, 4, 5, 6]), 1), HATS, "accents go round and pinned ones stay");
        assert_eq!(rotated(&HATS, &pin(&[0, 1, 2, 3, 4, 5, 6, 7]), 3), HATS, "accents go round and pinned ones stay");
        assert!(rotated(&[], &[], 1).is_empty(), "accents go round and pinned ones stay");
    }

    {
        let (normal, clap) = (skin(SampleSet::Normal, Hitsound::Normal), skin(SampleSet::Normal, Hitsound::Clap));
        let mut c = composer(&[(1000.0, clap.clone(), 70), (1500.0, clap.clone(), 40)]);
        c.history.update_external(|h| h.add_hit(MomentId(0), normal.clone()));
        c.default_hitsound_mode = true;
        let swap = [(key(1, clap.clone()), 70), (key(0, clap.clone()), 40)];
        assert_eq!(c.set_own_volumes(ROTATE_STEP, &swap), Err((key(0, clap.clone()), VolumeRefusal::Shared)));
        assert_eq!((volume(&c, 1, &clap), c.history.steps().len()), (Some(40), 0), "another hit of the moment in default hitsounding");
        c.default_hitsound_mode = false;
        assert_eq!(c.set_own_volumes(ROTATE_STEP, &swap), Ok(2), "another hit of the moment in default hitsounding");
        assert_eq!((volume(&c, 0, &normal), volume(&c, 0, &clap), volume(&c, 1, &clap)), (Some(70), Some(40), Some(70)));
    }
}
