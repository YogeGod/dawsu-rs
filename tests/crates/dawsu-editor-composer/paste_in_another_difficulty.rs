//! Hits copied in one difficulty and pasted in another one of the same song.

use dawsu_editor_composer::{Composer, HitKey, PasteAt, PasteReport};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
use dawsu_hitsounding::{Decompiled, MomentId, Place, decompile, model::DrumStrike};
use dawsu_osu_format::OsuFile;

/// A difficulty with a circle at each of `times`, each with a Normal hitnormal at 60%.
fn difficulty(times: &[i32]) -> Composer {
    let mut text = String::from("osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,60,1,0\n[HitObjects]\n");
    for time in times {
        text += &format!("256,192,{time},1,0,0:0:0:0:\n");
    }
    let file = OsuFile::read(text.into_bytes()).file;
    let Decompiled::Done(hits) = decompile(&file, &[], &|| false, &mut |_, _| {}) else { panic!("fixture") };
    Composer::new(hits)
}

fn hit(set: SampleSet, sound: Hitsound, index: u32) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(index) }
}

fn clap() -> SampleIdentity {
    hit(SampleSet::Soft, Hitsound::Clap, 0)
}

fn normal() -> SampleIdentity {
    hit(SampleSet::Normal, Hitsound::Normal, 0)
}

fn rim() -> SampleIdentity {
    SampleIdentity::File("rim.wav".into())
}

/// Adds these hits and selects them alone.
fn draw(composer: &mut Composer, hits: &[(f64, SampleIdentity, i32)]) {
    let mut keys = Vec::new();
    for (time, lane, volume) in hits {
        composer.apply("Draw", |h| {
            let found = h.moments().iter().position(|m| m.time().ms() == *time).map(MomentId);
            let moment = found.unwrap_or_else(|| h.add_moment(SongTime::from_ms(*time), *volume));
            h.add_hit_with_volume(moment, lane.clone(), *volume);
            keys.push(HitKey { moment: moment.0, lane: lane.clone() });
        });
    }
    composer.selected.replace(keys);
}

/// Every hit as (time, lane, volume), in time order.
fn hits(composer: &Composer) -> Vec<(f64, SampleIdentity, i32)> {
    let mut hits: Vec<_> =
        composer.hitsounds().moments().iter().flat_map(|m| m.hits().map(move |lane| (m.time().ms(), lane.clone(), m.hit_volume(lane)))).collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    hits
}

fn selected(composer: &Composer) -> Vec<(f64, SampleIdentity)> {
    let mut hits: Vec<_> = composer.selected.items().iter().map(|key| (composer.hitsounds().moments()[key.moment].time().ms(), key.lane.clone())).collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    hits
}

fn hand_over(from: &Composer, to: &mut Composer) {
    to.set_copied_hits(from.copied_hits().expect("copied hits"));
}

#[test]
fn each_hit_lands_at_its_exact_song_time_also_after_several_difficulties() {
    // The distance from the first hit does not add up to the time of the second in floating point.
    let (first, second) = (8194.03, 29947.6295);
    assert_ne!(first + (second - first), second);
    let mut hs = difficulty(&[]);
    draw(&mut hs, &[(first, clap(), 35), (second, rim(), 80)]);
    assert!(hs.copy());
    let mut between = difficulty(&[5000]);
    hand_over(&hs, &mut between);
    let mut gameplay = difficulty(&[1000]);
    hand_over(&between, &mut gameplay);

    let report = gameplay.paste_copied(PasteAt::SongTimes, |_| true);

    assert_eq!(report, PasteReport { added: 2, skipped: 0 });
    assert_eq!(hits(&gameplay), [(1000.0, normal(), 60), (first, clap(), 35), (second, rim(), 80)]);
    assert_eq!(hits(&between).len(), 1, "a difficulty on the way stays as it is");
    assert!(gameplay.lanes.contains(&rim()), "a sound without a row gets one");
    gameplay.undo();
    assert!(!gameplay.lanes.contains(&rim()));

    {
        let mut hs = difficulty(&[]);
        draw(&mut hs, &[(10_000.0, clap(), 80), (10_000.25, clap(), 40), (12_003.0, clap(), 50)]);
        hs.copy();
        let mut gameplay = difficulty(&[10_000, 12_000]);
        hand_over(&hs, &mut gameplay);

        assert_eq!(gameplay.paste_copied(PasteAt::SongTimes, |_| true), PasteReport { added: 3, skipped: 0 }, "hits close together stay apart");

        assert_eq!(
            hits(&gameplay),
            [(10_000.0, normal(), 60), (10_000.0, clap(), 80), (10_000.25, clap(), 40), (12_000.0, normal(), 60), (12_003.0, clap(), 50)]
        );
        let moments = gameplay.hitsounds().moments();
        assert_eq!(moments.len(), 4, "no gameplay object is added or removed");
        assert_ne!(moments[0].place(), Place::NoObject, "the hit at the time of the circle is on the circle");
        assert!(moments[0].has_hit(&clap()), "hits close together stay apart");
    }
}

#[test]
fn an_occupied_lane_keeps_its_hit_and_one_undo_removes_only_the_paste() {
    let mut hs = difficulty(&[]);
    draw(&mut hs, &[(1000.0, clap(), 35), (1500.0, clap(), 45)]);
    hs.copy();
    let mut gameplay = difficulty(&[1000, 1500]);
    draw(&mut gameplay, &[(1000.0, clap(), 90)]);
    let before = hits(&gameplay);
    let steps = gameplay.history.position();
    hand_over(&hs, &mut gameplay);

    assert_eq!(gameplay.paste_copied(PasteAt::SongTimes, |_| true), PasteReport { added: 1, skipped: 1 });
    assert_eq!(selected(&gameplay), [(1500.0, clap())], "only the new hit is selected");
    assert!(hits(&gameplay).contains(&(1000.0, clap(), 90)));
    let after = hits(&gameplay);
    gameplay.undo();
    assert_eq!((hits(&gameplay), gameplay.history.position()), (before.clone(), steps));
    gameplay.redo();
    assert_eq!(hits(&gameplay), after);

    let mut twice = difficulty(&[1000, 1500]);
    hand_over(&hs, &mut twice);
    twice.paste_copied(PasteAt::SongTimes, |_| true);
    draw(&mut twice, &[(1800.0, clap(), 20)]);
    twice.undo();
    let version = twice.history.version();
    assert_eq!(twice.paste_copied(PasteAt::SongTimes, |_| true), PasteReport { added: 0, skipped: 2 });
    assert!(twice.history.can_redo() && twice.history.version() == version, "a paste of nothing keeps Redo");

    {
        let mut hs = difficulty(&[]);
        draw(&mut hs, &[(1000.0, clap(), 35)]);
        hs.copy();
        let mut gameplay = difficulty(&[1000]);
        gameplay.apply("Loose hit on top", |h| {
            let moment = h.add_moment(SongTime::from_ms(1000.0), 70);
            h.add_hit_with_volume(moment, clap(), 70);
        });
        hand_over(&hs, &mut gameplay);
        assert_eq!(gameplay.paste_copied(PasteAt::SongTimes, |_| true), PasteReport { added: 0, skipped: 1 }, "a loose hit on top of the circle counts");
    }

    {
        let soft = hit(SampleSet::Soft, Hitsound::Normal, 0);
        let mut hs = difficulty(&[]);
        draw(&mut hs, &[(1000.0, soft.clone(), 35), (1000.0, clap(), 45)]);
        hs.copy();
        let mut gameplay = difficulty(&[1000]);
        gameplay.default_hitsound_mode = true;
        let whistle = hit(SampleSet::Drum, Hitsound::Whistle, 0);
        draw(&mut gameplay, &[(1000.0, whistle.clone(), 60)]);
        hand_over(&hs, &mut gameplay);
        assert_eq!(gameplay.paste_copied(PasteAt::SongTimes, |_| true), PasteReport { added: 2, skipped: 0 }, "default hitsounding swaps no hit");
        let mut want = [(1000.0, normal(), 60), (1000.0, soft, 35), (1000.0, clap(), 45), (1000.0, whistle, 60)];
        want.sort_by(|a, b| a.1.cmp(&b.1));
        assert_eq!(hits(&gameplay), want, "default hitsounding swaps no hit");
    }
}

#[test]
fn colour_and_drum_strength_come_along_without_the_row_of_the_other_kit() {
    let strike = DrumStrike { velocity: 47, row_id: Some("snare".into()) };
    let mut hs = difficulty(&[]);
    draw(&mut hs, &[(1000.0, clap(), 35)]);
    hs.apply("Record", |h| {
        h.set_strike(MomentId(0), &clap(), strike.clone());
        h.set_hit_color(MomentId(0), &clap(), Some("#112233"));
    });
    hs.copy();
    let mut gameplay = difficulty(&[1000]);
    hand_over(&hs, &mut gameplay);
    gameplay.paste_copied(PasteAt::SongTimes, |_| true);
    let pasted = &gameplay.hitsounds().moments()[0];
    assert_eq!(pasted.hit_color(&clap()), Some("#112233"));
    assert_eq!(pasted.strike(&clap()), Some(&DrumStrike { velocity: 47, row_id: None }));

    // Back in the difficulty they come from, the row is known again.
    let mut back = difficulty(&[1000]);
    hand_over(&gameplay, &mut back);
    back.paste_copied(PasteAt::Playhead(1000.0), |_| true);
    assert_eq!(back.hitsounds().moments()[0].strike(&clap()), Some(&strike));
}

#[test]
fn only_copied_hits_that_may_be_pasted_land() {
    let mut hs = difficulty(&[]);
    draw(&mut hs, &[(1000.0, clap(), 35), (1000.0, rim(), 45), (2000.0, rim(), 45)]);
    hs.copy();
    let mut gameplay = difficulty(&[1000]);
    hand_over(&hs, &mut gameplay);
    assert_eq!(gameplay.paste_copied(PasteAt::SongTimes, |lane| *lane != rim()), PasteReport { added: 1, skipped: 0 });
    assert_eq!(gameplay.hitsounds().moments().len(), 1);
    assert!(!gameplay.lanes.contains(&rim()));
    let selection = selected(&gameplay);
    assert_eq!(gameplay.paste_copied(PasteAt::SongTimes, |_| false), PasteReport::default());
    assert_eq!((selected(&gameplay), gameplay.history.position()), (selection, 1), "nothing to paste changes nothing");

    {
        let mut hs = difficulty(&[]);
        draw(&mut hs, &[(1000.0, clap(), 35)]);
        assert!(hs.copy(), "a copy of nothing keeps what was copied");
        hs.remove_selected();
        assert!(!hs.copy(), "a copy of nothing keeps what was copied");
        let mut gameplay = difficulty(&[]);
        assert!(gameplay.copied_hits().is_none(), "a copy of nothing keeps what was copied");
        hand_over(&hs, &mut gameplay);
        gameplay.paste_copied(PasteAt::SongTimes, |_| true);
        assert_eq!(hits(&gameplay), [(1000.0, clap(), 35)], "a copy of nothing keeps what was copied");
        assert!(hits(&hs).is_empty(), "a copy of nothing keeps what was copied");
    }
}
