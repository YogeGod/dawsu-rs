//! Export's More options, which came from the Copy window: they write what Copy writes, also after a
//! Save, and they leave the work in the other difficulties alone.

use super::left_out_tests::{SKIN, Set, difficulty, line, set};
use super::*;
use crate::export::{CopySwitches, last_export};
use dawsu_foundation::digest::sha256_hex;
use dawsu_foundation::safe_write::write_new;
use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
use dawsu_hitsounding::MomentId;
use dawsu_hitsounding::copy::CopyMode;

const SOURCE: [&str; 9] = [
    "256,192,1000,1,8,0:0:0:0:",
    "256,192,1500,1,0,2:0:3:40:",
    "100,100,2000,2,2,L|300:100,1,200,2|0,2:0|3:0,2:0:0:0:",
    "256,192,2500,1,2,0:0:0:60:",
    "256,192,4250,1,4,0:0:0:50:",
    "256,192,6000,1,8,0:0:0:0:",
    "256,192,7000,1,8,0:0:0:80:",
    "256,192,8000,1,0,2:0:3:40:",
    "256,192,9000,1,0,0:0:0:0:",
];
const TARGET: [&str; 9] = [
    "100,100,1000,1,0,0:0:0:0:",
    "100,100,1500,1,2,3:0:0:90:",
    "100,100,2000,2,0,L|300:100,1,200",
    "100,100,3500,1,4,0:0:0:0:",
    "100,100,4000,2,0,L|300:100,1,200",
    "100,100,6000,1,2,0:0:0:0:",
    "100,100,7000,1,0,0:0:0:5:",
    "100,100,8000,2,0,L|150:100,1,50",
    "100,100,9000,1,0,0:0:0:0:",
];
const MINE: &str = "Sample,900,0,\"bell.wav\",60";

/// [HS] with an addition alone at 6000, and [Easy] with a finish at 3500 and a timed sample of its own.
/// `mix`: two sounds of [HS] play at a slider start, and need a mixed file with a number.
fn opened_set(name: &str, mix: bool) -> Set {
    let samples = "[Events]\nSample,1000,0,\"bell.wav\",70\nSample,1500,0,\"soft-hitnormal3.wav\",70\nSample,3300,0,\"bell.wav\",70\n";
    let mut hits = SOURCE.to_vec();
    if mix {
        hits.insert(8, "300,192,8000,1,0,3:0:4:80:");
    }
    let source = difficulty(0, "HS", SKIN, &hits).replace("[Events]\n", samples);
    let easy = difficulty(0, "Easy", SKIN, &TARGET).replace("[Events]\n", &format!("[Events]\n{MINE}\n"));
    let mut set = set(name, &source, &[("easy", easy)], &["soft-hitnormal3.wav", "drum-hitnormal4.wav", "soft-hitclap3.wav", "bell.wav"]);
    draw(&mut set, 6000.0, &[Hitsound::Clap]);
    set
}

fn composer(set: &mut Set) -> &mut dawsu_editor_composer::Composer {
    &mut set.app.doc_session.document.as_mut().unwrap().composer
}

/// The hit at `ms` plays these sounds of number 3.
fn draw(set: &mut Set, ms: f64, sounds: &[Hitsound]) {
    let lane = |sound: &Hitsound| (SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(*sound), index: CustomIndex::new(3) }, 70);
    let lanes: Vec<_> = sounds.iter().map(lane).collect();
    composer(set).apply("Draw", |hits| {
        let at = hits.moments().iter().position(|moment| moment.time().ms() == ms).unwrap();
        hits.set_moment_state(MomentId(at), 70, lanes);
    });
}

fn choices(switches: &CopySwitches) -> ExportChoices {
    ExportChoices { switches: switches.clone(), ..ExportChoices::default() }
}

fn export(set: &mut Set, switches: &CopySwitches) {
    let id = set.preview_with(choices(switches).options(set.targets.clone()));
    set.write(id);
}

/// [Easy] and the sound files, by their contents.
fn written(set: &Set) -> (String, Vec<(String, String)>) {
    let sounds = folder_files(set.targets[0].parent().unwrap()).into_iter().filter(|(name, _)| name.ends_with(".wav"));
    (set.text(0), sounds.map(|(name, bytes)| (name, sha256_hex(&bytes))).collect())
}

/// Each switch with what the Copy window sent for it.
fn cases() -> Vec<(&'static str, CopySwitches, CopyOptions)> {
    let usual = CopySwitches::default;
    let copy = CopyOptions::default;
    let keep = CopyMode::OverwriteOnlyDefined;
    let beat = CopyOptions { mute_slider_ends: true, ..copy() };
    vec![
        ("keep", CopySwitches { keep_unmatched: true, ..usual() }, CopyOptions { mode: keep, ..copy() }),
        ("hitsounds", CopySwitches { hitsounds: false, ..usual() }, CopyOptions { copy_hitsounds: false, ..copy() }),
        ("bodies", CopySwitches { slider_bodies: false, ..usual() }, CopyOptions { copy_body_hitsounds: false, ..copy() }),
        ("sets", CopySwitches { sample_sets: false, ..usual() }, CopyOptions { copy_sample_sets: false, ..copy() }),
        ("five", CopySwitches { keep_five: false, ..usual() }, CopyOptions { always_preserve_5_volume: false, ..copy() }),
        ("number", CopySwitches { first_number: 500, ..usual() }, CopyOptions { start_index: 500, ..copy() }),
        ("silent", CopySwitches { never_silent: true, ..usual() }, CopyOptions { never_silent_hitnormals: true, ..copy() }),
        ("storyboard", CopySwitches { storyboard: true, ..usual() }, CopyOptions { copy_storyboarded_samples: true, ..copy() }),
        (
            "played",
            CopySwitches { storyboard: true, skip_played: false, ..usual() },
            CopyOptions { copy_storyboarded_samples: true, ignore_hitsound_satisfied_samples: false, ..copy() },
        ),
        (
            "any hit",
            CopySwitches { storyboard: true, skip_at_hits: true, ..usual() },
            CopyOptions { copy_storyboarded_samples: true, ignore_whenever_hitsound: true, ..copy() },
        ),
        ("ticks", CopySwitches { keep_unmatched: true, on_ticks: true, ..usual() }, CopyOptions { mode: keep, copy_to_slider_ticks: true, ..copy() }),
        ("slides", CopySwitches { keep_unmatched: true, on_slides: true, ..usual() }, CopyOptions { mode: keep, copy_to_slider_slides: true, ..copy() }),
        ("by beat", CopySwitches { mute_by_beat: true, ..usual() }, beat.clone()),
        (
            "beats",
            CopySwitches { mute_by_beat: true, beats: vec![1], muted_beats: vec![1, 2], ..usual() },
            CopyOptions { beat_divisors: vec![1], muted_divisors: vec![1, 2], ..beat.clone() },
        ),
        (
            "length",
            CopySwitches { mute_by_beat: true, beats: vec![1], muted_beats: vec![1, 2], muted_min_beats: 1.0, ..usual() },
            CopyOptions { beat_divisors: vec![1], muted_divisors: vec![1, 2], min_length: 1.0, ..beat.clone() },
        ),
        (
            "muted sound",
            CopySwitches { mute_by_beat: true, muted_number: Some(4), muted_set: Some(SampleSet::Drum), ..usual() },
            CopyOptions { muted_index: Some(4), muted_sample_set: Some(SampleSet::Drum), ..beat },
        ),
    ]
}

#[test]
fn each_switch_from_copy_writes_the_same_file_from_export_and_from_save() {
    let mut seen = Vec::new();
    for mix in [false, true] {
        let mut set = opened_set("switches-usual", mix);
        export(&mut set, &CopySwitches::default());
        seen.push(written(&set));
    }
    for (name, switches, options) in cases() {
        let mix = name == "number";
        let mut copied = opened_set("switches-copy", mix);
        copied.app.copy_hitsounds(copied.targets.clone(), options);
        wait_main(&mut copied.app);
        assert!(copied.app.shell.error.is_none(), "{name}: {:?}", copied.app.shell.error);
        copied.app.apply_output();
        wait_main(&mut copied.app);
        let mut exported = opened_set("switches-export", mix);
        export(&mut exported, &switches);
        assert_eq!(written(&exported), written(&copied), "{name}");
        assert!(!seen.contains(&written(&exported)), "{name} makes a difference");
        seen.push(written(&exported));

        // One more hit: from the window in one map, and with Ctrl+S in the other.
        let mut saved = opened_set("switches-save", mix);
        export(&mut saved, &switches);
        draw(&mut exported, 9000.0, &[Hitsound::Normal, Hitsound::Clap]);
        draw(&mut saved, 9000.0, &[Hitsound::Normal, Hitsound::Clap]);
        export(&mut exported, &switches);
        saved.app.set_export_on_save(true);
        if switches.clears_timed_samples() {
            assert!(saved.app.export_on_save_targets().unwrap_err().contains("timed samples"), "{name}");
            continue;
        }
        save_and_export(&mut saved);
        assert!(saved.app.export_on_save_targets().is_ok(), "{name}: {}", saved.app.status());
        assert_eq!(saved.text(0), exported.text(0), "{name} after a Save");
    }
}

/// Runs the Export that is kept with the map, as "Also export" does.
fn save_and_export(set: &mut Set) {
    save(&mut set.app);
    until(&mut set.app, "the export after the Save", |app| !app.is_busy() && !app.exports_after_save());
}

/// The type field of the object at `ms`: 8 for a clap.
fn sound(set: &Set, ms: u32) -> String {
    line(&set.text(0), &format!("100,100,{ms},")).split(',').nth(4).unwrap().to_owned()
}

/// The mapper gives the circle at `ms` another sound in osu!.
fn edit_in_osu(set: &Set, ms: u32, sound: u32) {
    let text = set.text(0);
    let hit = line(&text, &format!("100,100,{ms},"));
    let edited = format!("100,100,{ms},1,{sound},0:0:0:0:");
    write_new(&set.targets[0], text.replace(hit, &edited).as_bytes()).unwrap();
}

#[test]
fn timed_samples_in_the_other_difficulties_survive_a_save() {
    let mut set = opened_set("switches-timed", false);
    let keep = CopySwitches { keep_unmatched: true, storyboard: true, on_ticks: true, on_slides: true, ..CopySwitches::default() };
    export(&mut set, &keep);
    let samples = |set: &Set| set.text(0).lines().filter(|line| line.starts_with("Sample,")).map(str::to_owned).collect::<Vec<_>>();
    let first = samples(&set);
    assert!(first.contains(&MINE.to_owned()) && first.len() > 2, "{first:?}");
    set.app.set_export_on_save(true);
    draw(&mut set, 9000.0, &[Hitsound::Normal, Hitsound::Clap]);
    save_and_export(&mut set);
    assert_eq!(sound(&set, 9000), "8", "{}", set.app.status());
    assert_eq!(samples(&set), first, "none is lost and none comes twice");

    // Without Keep hits without a match they would go: a Save does not do that on its own.
    let id = set.preview_with(choices(&CopySwitches { storyboard: true, ..CopySwitches::default() }).options(set.targets.clone()));
    assert!(set.app.export_status().preview.is_some_and(|preview| preview.id == id));
    set.app.cancel_export_preview();
    let before = set.text(0);
    draw(&mut set, 6000.0, &[Hitsound::Normal, Hitsound::Finish]);
    save_and_export(&mut set);
    assert_eq!(set.text(0), before);
    assert!(set.app.status().contains("timed samples"), "{}", set.app.status());
}

#[test]
fn a_second_export_that_keeps_hits_without_a_match_keeps_the_mappers_own_changes_too() {
    let mut set = opened_set("switches-second", false);
    for sound in [Hitsound::Normal, Hitsound::Clap] {
        let lane = SampleIdentity::Standard { set: SampleSet::Soft, sound: Sound::Hit(sound), index: CustomIndex::new(0) };
        composer(&mut set).add(3500.0, lane, 70, 1.0);
    }
    let keep = CopySwitches { keep_unmatched: true, ..CopySwitches::default() };
    export(&mut set, &keep);
    assert_eq!([3500, 4000, 6000].map(|ms| sound(&set, ms)), ["8", "0", "8"], "3500 comes from the clap that was drawn there");
    edit_in_osu(&set, 6000, 4);
    draw(&mut set, 3500.0, &[]);
    draw(&mut set, 9000.0, &[Hitsound::Normal, Hitsound::Clap]);
    save(&mut set.app);
    let source = set.app.document().unwrap().path.clone();
    set.app = opened(&source);
    export(&mut set, &keep);
    assert_eq!([3500, 6000, 9000].map(|ms| sound(&set, ms)), ["8", "4", "8"], "the clap that [HS] no longer has stays here");
    // Overwriting takes that clap away, and leaves the mapper's change.
    export(&mut set, &CopySwitches::default());
    assert_eq!([3500, 6000, 9000].map(|ms| sound(&set, ms)), ["0", "4", "8"]);
}

#[test]
fn an_export_without_hitsounds_does_not_forget_the_mappers_own_changes() {
    let mut set = opened_set("switches-volumes-only", false);
    export(&mut set, &CopySwitches::default());
    edit_in_osu(&set, 1000, 4);
    export(&mut set, &CopySwitches { hitsounds: false, ..CopySwitches::default() });
    assert_eq!(sound(&set, 1000), "4");
    export(&mut set, &CopySwitches::default());
    assert_eq!(sound(&set, 1000), "4");
}

#[test]
fn the_switches_stay_with_the_map_and_an_older_dawsu_does_not_export_without_them() {
    let mut set = opened_set("switches-kept", false);
    export(&mut set, &CopySwitches::default());
    set.app.set_export_on_save(true);
    let usual = serde_json::to_value(set.app.document().unwrap().export_choices().unwrap()).unwrap();
    assert!(usual.get("switches").is_none() && usual.get("on_save_with_switches").is_none(), "{usual}");
    assert_eq!(usual["on_save"], true);

    let keep = CopySwitches { keep_unmatched: true, muted_set: Some(SampleSet::Drum), mute_by_beat: true, ..CopySwitches::default() };
    export(&mut set, &keep);
    save(&mut set.app);
    set.app.save_session().unwrap();
    let source = set.app.document().unwrap().path.clone();
    let app = opened(&source);
    let kept = app.document().unwrap().export_choices().unwrap();
    assert_eq!(kept.switches, keep);
    assert!(kept.runs_on_save());
    assert_eq!(serde_json::to_value(kept).unwrap()["on_save"], false, "what an older dawsu! reads");
}

#[test]
fn muting_by_beat_goes_before_mute_slider_ends() {
    let muted = |name: &str, ends: bool| {
        let mut set = opened_set(name, false);
        let switches = CopySwitches { mute_by_beat: true, ..CopySwitches::default() };
        let mut choices = choices(&switches);
        choices.slider_end_mute.enabled = ends;
        let id = set.preview_with(choices.options(set.targets.clone()));
        set.write(id);
        set.text(0)
    };
    assert_eq!(muted("switches-both-mutes", true), muted("switches-one-mute", false));
}

fn kept(set: &Set) -> Vec<f64> {
    set.plan().own[0].kept.iter().map(|change| change.time.ms()).collect()
}

/// [Easy] has a finish of its own at 3500.
#[test]
fn an_export_without_hitsounds_does_not_claim_the_sounds_that_are_there() {
    let mut set = opened_set("switches-claims-nothing", false);
    let off = CopySwitches { hitsounds: false, ..CopySwitches::default() };
    let before = set.text(0);
    // The first one changes volumes, and the second one nothing at all.
    for changes in [true, false] {
        let old = set.text(0);
        export(&mut set, &off);
        assert_eq!(set.text(0) != old, changes);
        set.preview_with(choices(&CopySwitches::default()).options(set.targets.clone()));
        assert!(set.plan().own[0].unknown > 0, "the window still says that it has its own sounds");
    }
    assert_ne!(set.text(0), before);
    set.app.set_export_on_save(true);
    draw(&mut set, 9000.0, &[Hitsound::Normal, Hitsound::Clap]);
    let before = set.text(0);
    save_and_export(&mut set);
    assert_eq!(set.text(0), before, "{}", set.app.status());

    // Of a known one the record still says where its hits came from, and what the mapper changed.
    export(&mut set, &CopySwitches::default());
    edit_in_osu(&set, 6000, 4);
    let from = |set: &Set| last_export::made_from(&last_export::path(&set.app.shell.data_root, &set.targets[0]).unwrap()).unwrap();
    let first = from(&set);
    draw(&mut set, 9000.0, &[Hitsound::Normal, Hitsound::Finish]);
    let give_up = OwnChoices { drop_all: set.targets.iter().cloned().collect(), ..OwnChoices::default() };
    let id = set.preview_with(ExportOptions { own: give_up, ..choices(&off).options(set.targets.clone()) });
    set.write(id);
    assert_eq!(from(&set), first);
    let id = set.preview_with(choices(&CopySwitches::default()).options(set.targets.clone()));
    assert_eq!(kept(&set), [6000.0]);
    set.write(id);
    assert_eq!([6000, 9000].map(|ms| sound(&set, ms)), ["4", "4"]);
}

#[test]
fn a_first_export_that_keeps_hits_without_a_match_knows_that_they_are_the_mappers() {
    let mut set = opened_set("switches-claims-matched", false);
    export(&mut set, &CopySwitches { keep_unmatched: true, ..CopySwitches::default() });
    assert_eq!([3500, 6000].map(|ms| sound(&set, ms)), ["4", "8"]);
    let id = set.preview_with(choices(&CopySwitches::default()).options(set.targets.clone()));
    assert_eq!((kept(&set), set.plan().own[0].unknown), (vec![3500.0], 0), "only the one that no hit landed on");
    set.write(id);
    assert_eq!([3500, 6000].map(|ms| sound(&set, ms)), ["4", "8"]);
}

#[test]
fn a_hit_on_a_slider_sounds_once_with_timed_samples_and_slider_ticks() {
    // [HS] has a whistle at 2500, on a tick of a slider in [Easy], and a finish at 4250 during another.
    let mut set = opened_set("switches-once", false);
    let ticks = |switches: &CopySwitches, set: &Set| {
        ExportChoices { tick_policy: dawsu_hitsounding::tick_render::TickPolicy::Render, ..choices(switches) }.options(set.targets.clone())
    };
    let used_ticks = |set: &Set| set.plan().tick_writes.values().map(Vec::len).sum::<usize>();
    let options = ticks(&CopySwitches { hitsounds: false, ..CopySwitches::default() }, &set);
    set.preview_with(options);
    assert_eq!(used_ticks(&set), 0, "without hitsounds there is nothing to write");
    let options = ticks(&CopySwitches::default(), &set);
    set.preview_with(options);
    assert_eq!(used_ticks(&set), 1);
    for (on_ticks, on_slides) in [(true, false), (false, true), (true, true)] {
        for _ in 0..2 {
            let options = ticks(&CopySwitches { keep_unmatched: true, on_ticks, on_slides, ..CopySwitches::default() }, &set);
            let id = set.preview_with(options);
            assert_eq!(used_ticks(&set), 0, "ticks {on_ticks}, slides {on_slides}");
            set.write(id);
            assert_eq!(set.text(0).lines().filter(|line| line.starts_with("Sample,2500,")).count(), 1);
        }
    }
}

/// "Use the export instead" is about the changes that a hit lands on. The others stay in the file.
#[test]
fn a_change_without_a_hit_stays_the_mappers_after_use_the_export_instead() {
    for range in [None, Some((3000.0, 7000.0))] {
        let mut set = opened_set("switches-give-way", false);
        export(&mut set, &CopySwitches::default());
        edit_in_osu(&set, 3500, 4);
        edit_in_osu(&set, 6000, 4);
        set.app.set_locators(3000.0, 7000.0, false);
        let mut options = choices(&CopySwitches { keep_unmatched: true, ..CopySwitches::default() }).options(set.targets.clone());
        options.copy.range = range;
        options.own.drop_all = set.targets.iter().cloned().collect();
        let id = set.preview_with(options);
        set.write(id);
        assert_eq!([3500, 6000].map(|ms| sound(&set, ms)), ["4", "8"]);
        let id = set.preview_with(choices(&CopySwitches::default()).options(set.targets.clone()));
        assert_eq!(kept(&set), [3500.0], "range: {range:?}");
        set.write(id);
        assert_eq!([3500, 6000].map(|ms| sound(&set, ms)), ["4", "8"]);
    }
}

#[test]
fn a_folder_export_that_failed_does_not_switch_also_export_off() {
    for closed in [false, true] {
        let mut set = opened_set("switches-failed-folder", false);
        export(&mut set, &CopySwitches::default());
        set.app.set_export_on_save(true);
        let folder = set.scratch.path("folder");
        std::fs::create_dir_all(&folder).unwrap();
        write_new(&folder.join("easy.osu"), b"a file of the mapper").unwrap();
        let options = choices(&CopySwitches::default()).options(set.targets.clone());
        let id = set.preview_with(ExportOptions { write_mode: ExportWriteMode::HitsoundOnly, hitsound_only_dir: Some(folder), ..options });
        set.app.run_export(id).unwrap();
        if closed {
            set.app.cancel_export_preview();
        }
        wait_main(&mut set.app);
        assert!(set.app.export_status().write_error.is_some() != closed);
        set.app.cancel_export_preview();
        draw(&mut set, 9000.0, &[Hitsound::Normal, Hitsound::Clap]);
        set.app.shell.error = None;
        save_and_export(&mut set);
        assert_eq!(sound(&set, 9000), "8", "{}", set.app.status());
        assert_eq!(set.app.export_on_save_targets(), Ok(set.targets.clone()), "closed: {closed}");
    }
}

#[test]
fn a_save_without_hitsounds_says_how_to_change_the_volumes_of_a_difficulty_it_left_out() {
    let mut set = opened_set("switches-left-out", false);
    export(&mut set, &CopySwitches { hitsounds: false, ..CopySwitches::default() });
    let before = set.text(0);
    set.app.set_export_on_save(true);
    composer(&mut set).apply("Volume", |hits| hits.set_volume(MomentId(0), 30));
    save_and_export(&mut set);
    assert_eq!(set.text(0), before);
    let says = "Easy has hitsounds of its own and was left out. To change its volumes, use Export.";
    assert!(set.app.status().contains(says), "{}", set.app.status());
}
