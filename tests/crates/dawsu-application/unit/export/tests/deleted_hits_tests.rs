//! A hit that was deleted or moved in the open difficulty leaves the other difficulties with the next
//! Export, without opening the map again.

use super::left_out_tests::{SKIN, Set, difficulty, line, set};
use super::*;
use crate::export::CopySwitches;
use dawsu_editor_composer::{Composer, HitKey};
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
use dawsu_hitsounding::MomentId;

const TIMES: [u32; 3] = [1000, 2000, 3000];

/// [HS] with one circle far away, and claps drawn at 1000 and 2000. They have a number and volume of
/// their own, so a Save writes a green line for each.
fn claps_drawn(name: &str, hs_mode: bool) -> Set {
    let circles = ["100,100,1000,1,0,0:0:0:0:", "100,100,2000,1,0,0:0:0:0:", "100,100,3000,1,0,0:0:0:0:", "100,100,5000,1,0,0:0:0:0:"];
    let source = difficulty(0, "HS", SKIN, &["256,192,5000,1,0,0:0:0:0:"]);
    let mut set = set(name, &source, &[("easy", difficulty(0, "Easy", SKIN, &circles))], &["soft-hitnormal3.wav", "soft-hitclap3.wav"]);
    set.app.set_hs_mode(hs_mode);
    for ms in [1000.0, 2000.0] {
        for sound in [Hitsound::Normal, Hitsound::Clap] {
            composer(&mut set).add(ms, lane(sound), 40, 1.0);
        }
    }
    set
}

fn lane(sound: Hitsound) -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(sound), index: CustomIndex::new(3) }
}

fn composer(set: &mut Set) -> &mut Composer {
    &mut set.app.doc_session.document.as_mut().unwrap().composer
}

fn select(set: &mut Set, ms: f64) {
    let composer = composer(set);
    let moment = composer.hitsounds().moments().iter().position(|moment| moment.time().ms() == ms && moment.hits().next().is_some()).unwrap();
    composer.selected.replace([Hitsound::Normal, Hitsound::Clap].map(|sound| HitKey { moment, lane: lane(sound) }));
}

fn delete(set: &mut Set, ms: f64) {
    select(set, ms);
    composer(set).remove_selected();
}

fn export(set: &mut Set, keep_unmatched: bool) {
    let switches = CopySwitches { keep_unmatched, ..CopySwitches::default() };
    let id = set.preview_with(ExportChoices { switches, ..ExportChoices::default() }.options(set.targets.clone()));
    set.plan();
    set.write(id);
}

/// The type field of the three circles: 8 for a clap.
fn sounds(set: &Set) -> [String; 3] {
    let text = set.text(0);
    TIMES.map(|ms| line(&text, &format!("100,100,{ms},")).split(',').nth(4).unwrap().to_owned())
}

#[test]
fn a_deleted_or_moved_hit_leaves_the_other_difficulties_with_the_next_export() {
    for (hs_mode, saved) in [(true, false), (true, true), (false, false), (false, true)] {
        let case = format!("hitsounding mode {hs_mode}, saved {saved}");
        let mut set = claps_drawn("deleted-hits", hs_mode);
        if saved {
            save(&mut set.app);
        }
        export(&mut set, false);
        assert_eq!(sounds(&set), ["8", "8", "0"], "{case}");

        delete(&mut set, 1000.0);
        select(&mut set, 2000.0);
        composer(&mut set).move_selected(1000.0, None, 1.0);
        export(&mut set, false);
        assert_eq!(sounds(&set), ["0", "0", "8"], "{case}");
        let text = set.text(0);

        for _ in 0..2 {
            composer(&mut set).history.undo();
        }
        export(&mut set, false);
        assert_eq!(sounds(&set), ["8", "8", "0"], "{case}, after Undo");
        for _ in 0..2 {
            composer(&mut set).history.redo();
        }
        export(&mut set, false);
        assert_eq!(set.text(0), text, "{case}, after Redo");

        save(&mut set.app);
        let source = set.app.document().unwrap().path.clone();
        reopen(&mut set.app, &source);
        export(&mut set, false);
        assert_eq!(set.text(0), text, "{case}, the same as after opening the map again");
    }
}

#[test]
fn a_deleted_hit_stays_only_with_keep_hits_without_a_match_and_a_save_takes_it_away_too() {
    let mut set = claps_drawn("deleted-hits-keep", true);
    save(&mut set.app);
    export(&mut set, false);
    delete(&mut set, 1000.0);
    export(&mut set, true);
    assert_eq!(sounds(&set), ["8", "8", "0"]);
    export(&mut set, false);
    assert_eq!(sounds(&set), ["0", "8", "0"]);

    set.app.set_export_on_save(true);
    delete(&mut set, 2000.0);
    save(&mut set.app);
    until(&mut set.app, "the export after the Save", |app| !app.is_busy() && !app.exports_after_save());
    assert_eq!(sounds(&set), ["0", "0", "0"], "{}", set.app.status());
}

/// The Save wrote a green line for the hit, which the next Save takes away with it.
#[test]
fn an_object_under_a_deleted_hit_sounds_the_same_before_and_after_the_save() {
    let source = difficulty(0, "HS", "0,500,4,2,2,70,1,0", &["256,192,5000,1,0,0:0:0:0:"]);
    let easy = difficulty(0, "Easy", SKIN, &["100,100,1000,1,0,0:0:0:0:", "100,100,5000,1,0,0:0:0:0:"]);
    let mut set = set("deleted-hits-line", &source, &[("easy", easy)], &["soft-hitnormal2.wav"]);
    set.app.set_hs_mode(true);
    let skin = |sound| SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(sound), index: CustomIndex::new(0) };
    for sound in [Hitsound::Normal, Hitsound::Clap] {
        composer(&mut set).add(1000.0, skin(sound), 40, 1.0);
    }
    save(&mut set.app);
    let saved = String::from_utf8(set.app.document().unwrap().file.to_bytes()).unwrap();
    assert!(saved.lines().any(|line| line.starts_with("1000,")), "a green line at the hit: {saved}");
    let moment = composer(&mut set).hitsounds().moments().iter().position(|moment| moment.time().ms() == 1000.0).unwrap();
    composer(&mut set).selected.replace([Hitsound::Normal, Hitsound::Clap].map(|sound| HitKey { moment, lane: skin(sound) }));
    composer(&mut set).remove_selected();
    export(&mut set, false);
    let unsaved = set.text(0);
    save(&mut set.app);
    let path = set.app.document().unwrap().path.clone();
    reopen(&mut set.app, &path);
    export(&mut set, false);
    assert_eq!(unsaved, set.text(0));
}

/// The Save mixes two sounds on a slider end into one file and gives it a green line, which the next
/// object plays under too.
#[test]
fn a_deleted_hit_leaves_an_object_under_the_mix_of_a_slider_end_alone() {
    let source = difficulty(0, "HS", "0,500,4,2,2,70,1,0", &["100,100,1000,2,0,L|200:100,1,100,0|0,0:0|0:0,0:0:0:0:", "256,192,2000,1,0,0:0:0:0:"]);
    let easy = difficulty(0, "Easy", SKIN, &["100,100,1750,1,0,0:0:0:0:", "100,100,3000,1,0,0:0:0:0:"]);
    let mut set = set("deleted-hits-mix", &source, &[("easy", easy)], &["soft-hitnormal2.wav", "soft-hitnormal3.wav"]);
    set.app.set_hs_mode(true);
    let normal = |index| SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(index) };
    let end = composer(&mut set).hitsounds().moments().iter().position(|moment| moment.time().ms() == 1500.0).unwrap();
    composer(&mut set).apply("Two sounds", |hits| hits.set_moment_state(MomentId(end), 70, [(normal(2), 70), (normal(3), 70)]));
    for sound in [Hitsound::Normal, Hitsound::Clap] {
        composer(&mut set).add(3000.0, lane(sound), 40, 1.0);
    }
    save(&mut set.app);
    export(&mut set, false);
    let under_the_mix = |set: &Set| line(&set.text(0), "100,100,1750,").to_owned();
    let before = under_the_mix(&set);
    assert_ne!(before, "100,100,1750,1,0,2:0:2:0:", "the number of the mix");
    delete(&mut set, 3000.0);
    export(&mut set, false);
    assert_eq!(under_the_mix(&set), before);
}

/// The Save puts the last sound of a circle of the mapper back, and with it the green line that other
/// objects play under.
#[test]
fn a_circle_that_keeps_its_sound_keeps_its_green_line_for_the_others_too() {
    for hs_mode in [false, true] {
        let source = difficulty(0, "Hard", "0,500,4,2,2,70,1,0", &["256,192,1000,1,0,0:0:0:0:", "256,192,5000,1,0,0:0:0:0:"]);
        let easy = difficulty(0, "Easy", SKIN, &["100,100,1500,1,0,0:0:0:0:", "100,100,5000,1,0,0:0:0:0:"]);
        let mut set = set("deleted-hits-refused", &source, &[("easy", easy)], &["soft-hitnormal2.wav"]);
        set.app.set_hs_mode(hs_mode);
        let skin = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) };
        composer(&mut set).apply("Skin sound", |hits| hits.set_moment_state(MomentId(0), 70, [(skin, 70)]));
        save(&mut set.app);
        composer(&mut set).apply("Delete", |hits| hits.set_moment_state(MomentId(0), 70, []));
        export(&mut set, false);
        let unsaved = set.text(0);
        save(&mut set.app);
        let path = set.app.document().unwrap().path.clone();
        reopen(&mut set.app, &path);
        export(&mut set, false);
        assert_eq!(unsaved, set.text(0), "hitsounding mode {hs_mode}");
    }
}
