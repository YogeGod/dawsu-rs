//! Each record says which difficulty its hits came from, so dawsu! knows who does not have the newest
//! ones yet.

use super::left_out_tests::{SKIN, Set, difficulty, set};
use super::*;
use crate::export::last_export;
use dawsu_foundation::safe_write::write_new;

/// A clap alone, two sounds that need a mix, and a slider with a whistle on its slide.
const SOURCE: [&str; 4] =
    ["256,192,1000,1,8,0:0:0:0:", "256,192,2000,1,0,2:0:3:70:", "300,192,2000,1,0,3:0:4:40:", "100,100,3000,2,2,L|200:100,1,100,2|0,2:0|3:0,2:0:0:0:"];
const TARGET: [&str; 3] = ["100,100,1000,1,0,0:0:0:0:", "100,100,2000,1,0,0:0:0:0:", "100,100,3000,2,0,L|200:100,1,100"];

fn opened_beside_two(name: &str, hs_mode: bool) -> Set {
    let source = difficulty(0, "HS", SKIN, &SOURCE).replace("[Events]\n", "[Events]\nSample,1500,0,\"bell.wav\",60\n");
    let targets = [("easy", difficulty(0, "Easy", SKIN, &TARGET)), ("hard", difficulty(0, "Hard", SKIN, &TARGET))];
    let mut set = set(name, &source, &targets, &["soft-hitnormal3.wav", "drum-hitnormal4.wav", "bell.wav"]);
    set.app.set_hs_mode(hs_mode);
    set
}

/// Draws a clap at `ms`, which needs no object in a [Hitsounds] difficulty.
fn draw(set: &mut Set, ms: f64) {
    let clap = SampleIdentity::File("bell.wav".into());
    set.app.doc_session.document.as_mut().unwrap().composer.add(ms, clap, 55, 1.0);
}

fn export(set: &mut Set, options: ExportOptions) {
    let id = set.preview_with(options);
    set.write(id);
}

fn all(set: &Set) -> ExportOptions {
    ExportOptions { targets: set.targets.clone(), ..ExportOptions::default() }
}

/// Which of the two do not have the newest hits, by the records as they are now.
fn behind(set: &mut Set) -> [bool; 2] {
    set.app.read_export_records();
    until(&mut set.app, "the records", |app| app.has_export_records());
    [0, 1].map(|target| set.app.is_behind(&set.targets[target].clone()))
}

#[test]
fn nobody_is_behind_after_an_export_until_the_next_hit_also_when_the_map_was_closed() {
    for hs_mode in [true, false] {
        let mut set = opened_beside_two("behind-reopened", hs_mode);
        assert_eq!(behind(&mut set), [hs_mode; 2], "nothing is known before the first Export, and [Hitsounds] is for all");
        draw(&mut set, if hs_mode { 2500.0 } else { 1000.0 });
        let options = all(&set);
        export(&mut set, options);
        assert_eq!(behind(&mut set), [false; 2]);
        save(&mut set.app);
        assert_eq!(behind(&mut set), [false; 2], "after the Save");
        let source = set.app.document().unwrap().path.clone();
        let easy = set.targets[0].clone();
        reopen(&mut set.app, &easy);
        assert_eq!((behind(&mut set)[1], set.app.was_exported_from_here(&set.targets[1])), (false, false), "its hits are from [HS]");
        reopen(&mut set.app, &source);
        assert_eq!(behind(&mut set), [false; 2], "after another open");
        assert!(set.app.was_exported_from_here(&easy));
        draw(&mut set, 3000.0);
        assert_eq!(behind(&mut set), [true; 2], "one more hit");
        set.app.doc_session.document.as_mut().unwrap().composer.history.undo();
        assert_eq!(behind(&mut set), [false; 2], "without it again");
    }
}

#[test]
fn an_export_of_a_part_of_the_song_does_not_say_that_all_hits_came_along() {
    let mut set = opened_beside_two("behind-range", true);
    let options = all(&set);
    export(&mut set, options);
    draw(&mut set, 1000.0);
    draw(&mut set, 3000.0);
    set.app.set_locators(900.0, 1100.0, false);
    let mut part = all(&set);
    part.copy.range = Some((900.0, 1100.0));
    export(&mut set, part);
    assert_eq!(behind(&mut set), [true; 2], "the hit at 3000 is missing");
    let options = all(&set);
    export(&mut set, options);
    assert_eq!(behind(&mut set), [false; 2]);
}

#[test]
fn a_record_of_an_older_dawsu_says_nothing_about_who_is_behind() {
    let mut set = opened_beside_two("behind-older", true);
    let options = all(&set);
    export(&mut set, options);
    draw(&mut set, 3000.0);
    let path = last_export::path(&set.app.shell.data_root, &set.targets[0]).unwrap();
    let record = std::fs::read(&path).unwrap();
    let (file, own) = last_export::decode(&record).unwrap();
    write_new(&path, &last_export::encode(&file.to_bytes(), &own).unwrap()).unwrap();
    assert_eq!(behind(&mut set), [false, true]);
    set.preview();
    assert_eq!(set.plan().own[0].unknown, 0, "the next Export still knows what the last one wrote");
}

/// Real maps, with a hit more, a hit less and another volume.
#[test]
fn a_save_and_another_open_do_not_make_the_others_look_behind_on_real_maps() {
    let pack = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/save-pack");
    let from = |app: &Application| {
        let document = app.document().unwrap();
        crate::export::behind::MadeFrom::of(&document.file, document.composer.hitsounds())
    };
    for map in ["owner/catalyst-hitsound-diff", "owner/catalyst-impetus-std", "owner/mukduk-lazer-v128-bom", "synthetic/custom-samples-and-edges"] {
        for hs_mode in [true, false] {
            let scratch = Scratch::new("behind-real");
            let path = scratch.path("map.osu");
            std::fs::copy(pack.join(map).with_extension("osu"), &path).unwrap();
            let path = path.canonicalize().unwrap();
            let mut app = opened(&path);
            app.set_hs_mode(hs_mode);
            let first = from(&app);
            app.doc_session.document.as_mut().unwrap().composer.apply("Change", |hits| {
                let filled: Vec<_> = (0..hits.moments().len()).filter(|at| hits.moments()[*at].hits().count() > 1).take(3).collect();
                let lane = hits.moments()[filled[0]].hits().last().unwrap().clone();
                hits.remove_hit(dawsu_hitsounding::MomentId(filled[0]), &lane);
                hits.set_volume(dawsu_hitsounding::MomentId(filled[1]), 35);
            });
            let edited = from(&app);
            assert_ne!(edited, first, "{map}");
            save(&mut app);
            reopen(&mut app, &path);
            assert_eq!(from(&app), edited, "{map} in hitsounding mode: {hs_mode}");
        }
    }
}

#[test]
fn a_difficulty_without_a_name_matches_no_record() {
    let mut set = opened_beside_two("behind-no-name", false);
    let source = set.app.document().unwrap().path.clone();
    let text = std::fs::read_to_string(&source).unwrap().replace("Version:HS", "Version:");
    write_new(&source, text.as_bytes()).unwrap();
    let easy = set.targets[0].clone();
    reopen(&mut set.app, &easy);
    reopen(&mut set.app, &source);
    let options = all(&set);
    export(&mut set, options);
    draw(&mut set, 1000.0);
    assert_eq!(behind(&mut set), [false; 2], "another one without a name looks the same");
    assert!(!set.app.was_exported_from_here(&easy));
}
