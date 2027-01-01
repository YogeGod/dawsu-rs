//! Repeat…: where the copies land, and what they leave alone.

use dawsu_editor::tempo::{SnapSpacing, TempoMap, TimingSection};
use dawsu_editor_composer::{BarPosition, Composer, HitKey, MAX_REPEAT_GAP, RepeatCounts, RepeatSuggestion};
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SongTime, Sound};
use dawsu_hitsounding::model::DrumStrike;
use dawsu_hitsounding::{Decompiled, MomentId, decompile};
use dawsu_osu_format::OsuFile;

/// Ludicin - Signal: 170 BPM, the first beat at -24 ms.
const BEAT: f64 = 352.941176470588;
const STEP: f64 = BEAT / 4.0;

fn section(start: f64, beat_length_ms: f64, beats_per_bar: u32) -> TimingSection {
    TimingSection { start: SongTime::from_ms(start), beat_length_ms, beats_per_bar }
}

fn standard(set: SampleSet, sound: Hitsound) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(sound), index: CustomIndex::new(0) }
}

fn kick() -> SampleIdentity {
    SampleIdentity::File("Kick.wav".into())
}

fn snare() -> SampleIdentity {
    SampleIdentity::File("snare_a.wav".into())
}

/// A map with a plain circle at each time, on the grid of Signal.
fn signal(circles: &[i32]) -> Composer {
    let mut map = String::from("osu file format v14\n[General]\nMode:0\n[TimingPoints]\n-24,352.941176470588,4,1,0,60,1,0\n[HitObjects]\n");
    for time in circles {
        map.push_str(&format!("256,192,{time},1,0,0:0:0:0:\n"));
    }
    let map = OsuFile::read(map.into_bytes()).file;
    let Decompiled::Done(hits) = decompile(&map, &[], &|| false, &mut |_, _| {}) else { panic!("fixture") };
    let mut c = Composer::new(hits);
    c.tempo = TempoMap::new(vec![section(-24.0, BEAT, 4)]);
    c
}

/// Every hit of `lane`: its time and volume, in time order.
fn hits_of(c: &Composer, lane: &SampleIdentity) -> Vec<(f64, i32)> {
    let mut hits: Vec<_> = c.hitsounds().moments().iter().filter(|m| m.has_hit(lane)).map(|m| (m.time().ms(), m.hit_volume(lane))).collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    hits
}

fn times_of(c: &Composer, lane: &SampleIdentity) -> Vec<f64> {
    hits_of(c, lane).into_iter().map(|(time, _)| time).collect()
}

#[track_caller]
fn assert_times(found: &[f64], wanted: &[f64]) {
    assert!(found.len() == wanted.len() && found.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-3), "found {found:?}, wanted {wanted:?}");
}

/// Kick on 1 and snare on 2 and 4 in bars 5 to 8, on the rounded times of the objects, selected.
fn four_bars(c: &mut Composer) {
    let mut keys = Vec::new();
    for bar in 4..8 {
        for (beat, lane) in [(0, kick()), (1, snare()), (3, snare())] {
            c.add((-24.0 + f64::from(bar * 4 + beat) * BEAT).floor(), lane, 80, 0.0);
            keys.push(c.selected.primary().unwrap().clone());
        }
    }
    c.selected.replace(keys);
}

#[test]
fn each_copy_lands_on_the_beat_it_belongs_to() {
    for start in [5975.0, 5976.0, 29975.0, 29976.0] {
        for (gap, steps) in [(1, 1.0), (2, 2.0), (64, 64.0)] {
            let mut c = signal(&[]);
            c.add(start, kick(), 80, 0.0);
            let _ = c.repeat_selected(1, gap);
            let times = times_of(&c, &kick());
            assert_eq!(times.len(), 2, "start {start}, gap {gap}: {times:?}");
            let moved = times[1] - times[0];
            assert!((moved - steps * STEP).abs() < 0.05, "start {start}, gap {gap}: moved {moved} ms");
        }
    }

    {
        let mut c = signal(&[5975, 6063, 6152]);
        c.add(5975.0, kick(), 70, 5.0);
        let _ = c.repeat_selected(2, 1);
        assert_eq!(times_of(&c, &kick()), [5975.0, 6063.0, 6152.0], "a copy takes the object of its beat");
        assert_eq!(c.hitsounds().moments().len(), 3, "no loose hit beside an object");
    }

    {
        // Across a tempo change, a copy keeps its own distance to the line.
        let mut c = signal(&[]);
        // The red line stands 0.6 ms after the line of the old grid: that sliver is no step.
        c.tempo = TempoMap::new(vec![section(0.0, 400.0, 4), section(1600.6, 200.0, 4)]);
        c.add(1200.0, kick(), 70, 0.0);
        let first = c.selected.primary().unwrap().clone();
        c.add(1237.0, snare(), 70, 0.0);
        c.selected.add(first);
        let _ = c.repeat_selected(3, 4);
        assert_times(&times_of(&c, &kick()), &[1200.0, 1600.6, 1800.6, 2000.6]);
        assert_times(&times_of(&c, &snare()), &[1237.0, 1637.6, 1837.6, 2037.6]);
    }

    {
        // Duplicate and the arrow keys step as before.
        let mut c = signal(&[]);
        c.add(5975.0, kick(), 80, 0.0);
        c.duplicate();
        assert_times(&times_of(&c, &kick()), &[5975.0, 5975.0 + STEP]);
        let grid = c.tempo.grid_step(SongTime::from_ms(5975.0), 1, SnapSpacing::fraction(4).unwrap());
        assert!((grid.ms() - 5976.0).abs() < 1e-3, "the global grid still steps to the next line");
    }
}

#[test]
fn four_bars_repeat_from_bar_nine() {
    let mut c = signal(&[]);
    four_bars(&mut c);
    let _ = c.repeat_selected(3, 64);
    let kicks = times_of(&c, &kick());
    assert_eq!((kicks.len(), times_of(&c, &snare()).len()), (16, 32));
    let shift = 16.0 * BEAT;
    for copy in 1..=3 {
        for bar in 0..4 {
            assert!((kicks[copy * 4 + bar] - kicks[bar] - copy as f64 * shift).abs() < 0.05, "copy {copy}: {kicks:?}");
        }
    }
    assert!((kicks[4] - 11270.06).abs() < 1.0, "the first copy starts at bar 9, not at {}", kicks[4]);
    assert_eq!(c.selected.items().len(), 36, "the new hits are selected");
    c.undo();
    assert_eq!(times_of(&c, &kick()).len(), 4, "one Undo takes all copies back");
}

#[test]
fn a_copy_that_is_already_there_adds_no_hit_and_no_undo_step() {
    let mut c = signal(&[5975, 6063]);
    c.add(6063.0, kick(), 30, 5.0);
    c.add(5975.0, kick(), 70, 5.0);
    c.apply("volumes", |h| {
        h.set_hit_volume(MomentId(0), &kick(), 70);
        h.set_hit_volume(MomentId(1), &kick(), 30);
    });
    let selected = c.selected.snapshot();
    c.add(9000.0, snare(), 70, 0.0);
    c.undo();
    c.selected.restore(selected.clone());
    c.mark_saved();
    let (version, position) = (c.history.version(), c.history.position());

    let _ = c.repeat_selected(1, 1);
    assert_eq!(hits_of(&c, &kick()), [(5975.0, 70), (6063.0, 30)]);
    assert!(!c.dirty(), "nothing to save");
    assert_eq!((c.history.version(), c.history.position()), (version, position));
    assert!(c.history.can_redo(), "Redo stays");
    assert_eq!(c.selected.snapshot(), selected);

    {
        let mut c = signal(&[]);
        c.add(1000.0, kick(), 70, 0.0);
        let first = c.selected.primary().unwrap().clone();
        c.add(1000.0 + 2.0 * STEP, kick(), 40, 0.0);
        c.selected.add(first);
        let _ = c.repeat_selected(3, 1);
        let times: Vec<_> = (0..6).map(|i| 1000.0 + f64::from(i) * STEP).collect();
        assert_times(&times_of(&c, &kick()), &times);
        assert_eq!(c.selected.items().len(), 4, "two copies on one place are one hit");
    }

    {
        let mut c = signal(&[]);
        c.add(1000.0, kick(), 70, 0.0);
        let original = c.selected.snapshot();
        assert!(!c.repeat_selected(1, 1025), "the gap limit stays at 1024 steps");
        assert!(c.repeat_selected(1, 1024));
        c.selected.restore(original);
        assert!(!c.repeat_selected(1, 1024), "the second attempt adds nothing");
    }

    {
        let mut c = signal(&[]);
        c.add(1000.0, kick(), 70, 0.0);
        let source = c.selected.primary().unwrap().clone();
        c.add(1000.0 + STEP + 1e-9, kick(), 70, 0.0);
        c.selected.replace([source]);
        assert_eq!(c.repeat_with_report(1, 1).unwrap().counts, Some(RepeatCounts { added: 0, hitnormals: 0, skipped: 1 }), "hits a rounding apart are one hit");
    }
}

#[test]
fn hits_that_are_already_there_keep_volume_color_and_strike() {
    let mut c = signal(&[]);
    c.add(1000.0, kick(), 70, 0.0);
    let source = c.selected.primary().unwrap().clone();
    c.add(1000.0 + STEP, kick(), 25, 0.0);
    let there = c.selected.primary().unwrap().clone();
    c.apply("style", |h| {
        h.set_hit_color(MomentId(source.moment), &kick(), Some("#ff0000"));
        h.set_strike(MomentId(source.moment), &kick(), DrumStrike { velocity: 111, row_id: Some("snare".into()) });
        h.set_hit_color(MomentId(there.moment), &kick(), Some("#00ff00"));
        h.set_strike(MomentId(there.moment), &kick(), DrumStrike { velocity: 12, row_id: None });
    });
    c.selected.replace([source]);
    let _ = c.repeat_selected(2, 1);

    let kept = &c.hitsounds().moments()[there.moment];
    assert_eq!((kept.hit_volume(&kick()), kept.hit_color(&kick()), kept.strike(&kick()).unwrap().velocity), (25, Some("#00ff00"), 12));
    let new: Vec<_> = c.selected.items().iter().cloned().collect();
    assert_eq!(new.len(), 1, "only the added hit is selected, not the one that was there");
    let added = &c.hitsounds().moments()[new[0].moment];
    assert!((added.time().ms() - 1000.0 - 2.0 * STEP).abs() < 1e-3);
    assert_eq!((added.hit_volume(&kick()), added.hit_color(&kick())), (70, Some("#ff0000")));
    assert_eq!(added.strike(&kick()), Some(&DrumStrike { velocity: 111, row_id: Some("snare".into()) }));
}

#[test]
fn default_mode_adds_only_what_fits_beside_the_hits_that_are_there() {
    let mut c = signal(&[1000, 1088]);
    c.default_hitsound_mode = true;
    let (soft, drum) = (standard(SampleSet::Soft, Hitsound::Clap), standard(SampleSet::Drum, Hitsound::Whistle));
    let normals: Vec<_> = c.hitsounds().moments().iter().map(|m| m.hits().next().unwrap().clone()).collect();
    let other = standard(SampleSet::Drum, Hitsound::Normal);
    assert_ne!(normals[0], other);
    c.apply("fill", |h| {
        h.set_volume(MomentId(0), 90);
        h.add_hit_with_volume(MomentId(0), soft.clone(), 90);
        h.set_volume(MomentId(1), 40);
        h.remove_hit(MomentId(1), &normals[1]);
        h.add_hit_with_volume(MomentId(1), other.clone(), 40);
        h.add_hit_with_volume(MomentId(1), drum.clone(), 40);
        h.add_hit_with_volume(MomentId(1), kick(), 15);
        h.set_hit_color(MomentId(1), &drum, Some("#00ff00"));
    });
    c.selected.replace([HitKey { moment: 0, lane: normals[0].clone() }, HitKey { moment: 0, lane: soft }]);
    let _ = c.repeat_selected(1, 1);

    let there = &c.hitsounds().moments()[1];
    assert!(there.has_hit(&other) && !there.has_hit(&normals[0]), "the hitnormal that was there stays");
    assert_eq!((there.hit_volume(&other), there.hit_volume(&drum), there.hit_volume(&kick())), (40, 40, 15));
    assert_eq!(there.hit_color(&drum), Some("#00ff00"));
    // One addition set per moment: the copied clap takes the set that is there.
    let clap = standard(SampleSet::Drum, Hitsound::Clap);
    assert!(there.has_hit(&clap));
    assert_eq!(there.hit_volume(&clap), 40);
    assert_eq!(c.selected.items().iter().cloned().collect::<Vec<_>>(), [HitKey { moment: 1, lane: clap }]);
}

#[test]
fn a_repeated_addition_gets_its_hitnormal_in_default_mode() {
    let mut c = signal(&[]);
    c.default_hitsound_mode = true;
    let (clap, normal) = (standard(SampleSet::Soft, Hitsound::Clap), standard(SampleSet::Soft, Hitsound::Normal));
    c.add(1000.0, clap.clone(), 60, 0.0);
    let _ = c.repeat_selected(2, 1);
    assert_times(&times_of(&c, &clap), &[1000.0, 1000.0 + STEP, 1000.0 + 2.0 * STEP]);
    assert_eq!(hits_of(&c, &normal).iter().map(|(_, volume)| *volume).collect::<Vec<_>>(), [60, 60]);
    assert_eq!(c.selected.items().len(), 2);

    {
        let mut c = signal(&[]);
        c.default_hitsound_mode = true;
        c.add(1000.0, standard(SampleSet::Soft, Hitsound::Clap), 60, 0.0);
        let hits = |c: &Composer| c.hitsounds().moments().iter().map(|m| m.hits().count()).sum::<usize>();
        let before = hits(&c);
        let preview = c.repeat_with_report(2, 1).unwrap();
        assert_eq!(preview.counts, Some(RepeatCounts { added: 2, hitnormals: 2, skipped: 0 }), "the preview counts the new hitnormals");
        assert_eq!(hits(&c), before + 4, "the preview counts the new hitnormals");
    }
}

/// The bars of the red lines, as the editor shows them without its own time signatures.
fn suggest(c: &Composer) -> Option<RepeatSuggestion> {
    c.suggest_repeat(|time| {
        let at = c.tempo.bar_beat_at(time);
        BarPosition { bar: at.bar, beat: at.beat, beat_fraction: at.beat_fraction, meter: (c.tempo.section_at(time).beats_per_bar, 4) }
    })
}

fn bars(bars: u32, gap_steps: u32) -> Option<RepeatSuggestion> {
    Some(RepeatSuggestion { gap_steps, bars: Some(bars) })
}

fn steps(gap_steps: u32) -> Option<RepeatSuggestion> {
    Some(RepeatSuggestion { gap_steps, bars: None })
}

/// Selects a new kick on each of these beats of Signal.
fn kicks(c: &mut Composer, beats: &[f64]) {
    let mut keys = Vec::new();
    for beat in beats {
        c.add(-24.0 + beat * BEAT, kick(), 80, 0.0);
        keys.push(c.selected.primary().unwrap().clone());
    }
    c.selected.replace(keys);
}

#[test]
fn a_filled_selection_repeats_in_bars() {
    let mut c = signal(&[]);
    assert_eq!(suggest(&c), None);
    four_bars(&mut c);
    assert_eq!(suggest(&c), bars(4, 64));
    c.spacing = SnapSpacing::fraction(3).unwrap();
    assert_eq!(suggest(&c), bars(4, 48));
    c.spacing = SnapSpacing::new(4, 1).unwrap();
    assert_eq!(suggest(&c), bars(4, 4), "a long snap has fewer steps");

    let mut c = signal(&[]);
    kicks(&mut c, &[16.0, 17.0, 18.0, 19.0]);
    assert_eq!(suggest(&c), bars(1, 16));

    {
        let mut c = signal(&[]);
        // Kicks on 1 of four 7/8 bars.
        kicks(&mut c, &[0.0, 3.5, 7.0, 10.5]);
        let shown = c.suggest_repeat(|time| {
            let eighths = (time.ms() + 24.0) / (BEAT / 2.0);
            let whole = (eighths + 1e-9).floor();
            BarPosition { bar: 1 + whole as i64 / 7, beat: 1 + whole as u32 % 7, beat_fraction: (eighths - whole).max(0.0), meter: (7, 8) }
        });
        assert_eq!(shown, bars(4, 56), "the shown meter counts, not the one of the red line");
    }
}

#[test]
fn a_selection_without_a_clear_length_in_bars_repeats_in_steps() {
    for (beats, wanted) in [
        (&[16.0][..], 1),
        (&[16.0, 16.5], 3),
        // Bars 6 and 7 are empty.
        (&[16.0, 30.0], 57),
    ] {
        let mut c = signal(&[]);
        kicks(&mut c, beats);
        assert_eq!(suggest(&c), steps(wanted), "{beats:?}");
    }
    // A very long selection still opens with a valid gap.
    let mut c = signal(&[]);
    kicks(&mut c, &[16.0, 16.0 + 400.0]);
    assert_eq!(suggest(&c), steps(MAX_REPEAT_GAP));
}

#[test]
fn bars_that_change_before_the_copy_repeat_in_steps() {
    let mut c = signal(&[]);
    four_bars(&mut c);
    let at = |beat: f64| -24.0 + beat * BEAT;
    // Another meter inside the selection, or where the first copy goes.
    for change in [24.0, 32.0] {
        c.tempo = TempoMap::new(vec![section(-24.0, BEAT, 4), section(at(change), BEAT, 3)]);
        assert_eq!(suggest(&c), steps(61), "3/4 from beat {change}");
    }
    // A red line in the middle of a bar starts a new bar there.
    c.tempo = TempoMap::new(vec![section(-24.0, BEAT, 4), section(at(26.0), BEAT, 4)]);
    assert_eq!(suggest(&c), steps(61));
    // Another tempo from bar 9 on: still four bars.
    c.tempo = TempoMap::new(vec![section(-24.0, BEAT, 4), section(at(32.0), 300.0, 4)]);
    assert_eq!(suggest(&c), bars(4, 64));
}

#[test]
fn the_preview_is_what_repeat_does() {
    let mut c = signal(&[11270]);
    four_bars(&mut c);
    let source = c.selected.snapshot();
    c.add(11270.0, kick(), 20, 5.0);
    c.selected.restore(source);
    let (version, count) = (c.history.version(), c.hitsounds().moments().len());
    let preview = c.repeat_preview(3, 64).unwrap();
    assert_eq!((c.history.version(), c.hitsounds().moments().len()), (version, count), "a preview changes nothing");
    assert_eq!(preview.first_ms, 11270.0, "the object the first copy attaches to");
    assert_eq!(preview.counts, Some(RepeatCounts { added: 35, hitnormals: 0, skipped: 1 }));

    let before = times_of(&c, &kick()).len() + times_of(&c, &snare()).len();
    assert_eq!(c.repeat_with_report(3, 64), Some(preview));
    let after: Vec<_> = [times_of(&c, &kick()), times_of(&c, &snare())].concat();
    assert_eq!(after.len(), before + 35);
    assert!((after.iter().copied().fold(0.0, f64::max) - preview.last_ms).abs() < 1e-6);

    {
        let mut c = signal(&[]);
        kicks(&mut c, &(0..400).map(|i| f64::from(i) / 2.0).collect::<Vec<_>>());
        let preview = c.repeat_preview(64, 800).unwrap();
        assert_eq!(preview.counts, None);
        assert_eq!(c.repeat_with_report(64, 800).unwrap().counts.unwrap().added, 400 * 64);
        for (copies, gap) in [(0, 1), (65, 1), (1, 0), (1, MAX_REPEAT_GAP + 1)] {
            assert_eq!(c.repeat_with_report(copies, gap), None);
        }
    }
}
