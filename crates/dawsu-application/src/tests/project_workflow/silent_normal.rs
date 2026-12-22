use super::*;
use dawsu_hitsounding::{MomentId, Place};
use std::fs;

const MAP: &str = "osu file format v14\n[General]\nMode:0\nSampleSet:Soft\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,2,0,80,1,0\n[HitObjects]\n";

#[test]
fn silent_normal_circle_and_slider_tail_survive_restart() {
    for index in [1, 5] {
        let scratch = Scratch::new("silent-normal-reopen");
        let dir = scratch.path("map");
        fs::create_dir(&dir).unwrap();
        let path = dir.join("test [Hard].osu");
        let suffix = if index == 1 { "" } else { "5" };
        let clap = format!("drum-hitclap{suffix}.wav");
        wav(&dir.join(&clap), 4096);
        let blank = dir.join(format!("normal-hitnormal{suffix}.wav"));
        let sibling = format!("{MAP}256,192,500,1,0,2:0:{index}:0:\n");
        fs::write(dir.join("other.osu"), &sibling).unwrap();
        let untouched = "256,192,5000,1,0,0:0:0:0:";
        fs::write(&path, format!("{MAP}186,85,1000,1,0,0:0:0:0:\n256,192,2000,2,0,L|356:192,1,100,0|0,0:0|0:0,0:0:0:0:\n{untouched}\n")).unwrap();
        let lane = dawsu_hitsounding::rules::read_sample_file_name(&clap).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open(&mut app, path.clone());
        app.doc_session.document.as_mut().unwrap().composer.apply("Claps", |hits| {
            let tail = hits.moments().iter().position(|m| matches!(m.place(), Place::SliderNode { node: 1, .. })).unwrap();
            for id in [0, tail] {
                hits.set_moment_state(MomentId(id), 80, [(lane.clone(), 80)]);
            }
        });
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(fs::read(&blank).unwrap(), crate::STANDARD_SILENT_WAV);
        assert!(!dir.join(format!("soft-hitnormal{suffix}.wav")).exists());
        assert_eq!(fs::read_to_string(dir.join("other.osu")).unwrap(), sibling);
        let bytes = fs::read_to_string(&path).unwrap();
        assert!(bytes.contains(untouched), "{bytes}");
        drop(app);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open(&mut app, path.clone());
        let hits = app.document().unwrap().composer.hitsounds();
        let edited: Vec<_> = hits.moments().iter().filter(|m| m.has_hit(&lane)).collect();
        assert_eq!(edited.len(), 2);
        assert!(edited.iter().all(|m| m.hits().count() == 1));
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(fs::read_to_string(path).unwrap(), bytes);
    }
}

#[test]
fn silent_normal_default_preserves_saved_choice() {
    use crate::AdditionOnlyNormal::{Difficulty, Silent};
    assert_eq!(crate::ExportOptions::default().addition_only_normal, Silent);
    let mut choices = crate::ExportChoices::default();
    assert_eq!(choices.addition_only_normal, Silent);
    choices.addition_only_normal = Difficulty;
    let old: crate::ExportChoices = serde_json::from_value(serde_json::to_value(choices).unwrap()).unwrap();
    assert_eq!(old.addition_only_normal, Difficulty);
}

#[test]
fn silent_normal_thrash_circle_reuses_blank_or_avoids_a_full_index() {
    for case in ["free", "reused", "full"] {
        let scratch = Scratch::new("silent-normal-thrash");
        let dir = scratch.path("map");
        fs::create_dir(&dir).unwrap();
        let path = dir.join("test [Hard].osu");
        let blank = dir.join("soft-hitnormal5.wav");
        let clap = "drum-hitclap5.wav";
        wav(&dir.join(clap), 4096);
        wav(&dir.join("drum-hitnormal5.wav"), 4096);
        let expected = if case == "reused" { crate::sample_checks::silent_wav_44(44100, 2) } else { crate::STANDARD_SILENT_WAV.to_vec() };
        if case == "reused" {
            fs::write(&blank, &expected).unwrap();
        }
        if case == "full" {
            wav(&dir.join("SOFT-HITNORMAL5.OGG"), 4096);
            wav(&dir.join("normal-hitnormal5.wav"), 4096);
        }
        let bytes = format!("{}186,85,60039,1,0,3:0:0:0:\n", MAP.replace("4,2,0,80", "4,2,5,80"));
        fs::write(&path, bytes).unwrap();
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open(&mut app, path.clone());
        let lane = dawsu_hitsounding::rules::read_sample_file_name(clap).unwrap();
        app.doc_session.document.as_mut().unwrap().composer.apply("Clap", |hits| hits.set_moment_state(MomentId(0), 80, [(lane.clone(), 80)]));
        save_through_summary(&mut app, scratch.path("backups"));
        let out = fs::read_to_string(&path).unwrap();
        if case == "full" {
            assert!(!blank.exists());
            let made = ledger(&app);
            assert!(made.iter().any(|name| name.contains("-hitnormal") && fs::read(dir.join(name)).unwrap() == crate::STANDARD_SILENT_WAV), "{made:?} {out}");
            assert!(made.iter().any(|name| name.contains("-hitclap")));
            continue;
        }
        assert!(out.contains("186,85,60039,1,8,2:3:0:0:"), "{out}");
        assert_eq!(fs::read(&blank).unwrap(), expected);
        assert_eq!(ledger(&app).contains(&"soft-hitnormal5.wav".into()), case == "free");
        let normal = dawsu_hitsounding::rules::read_sample_file_name("drum-hitnormal5.wav").unwrap();
        app.doc_session.document.as_mut().unwrap().composer.apply("Kick", |hits| hits.add_hit(MomentId(0), normal));
        save_through_summary(&mut app, scratch.path("backups"));
        assert!(fs::read_to_string(&path).unwrap().contains("60039,1,8,3:"));
        assert_eq!(blank.exists(), case == "reused");
        assert!(dir.join(clap).exists());
    }
}

fn one_map(scratch: &Scratch, objects: &str) -> (PathBuf, PathBuf, SampleIdentity) {
    let dir = scratch.path("map");
    fs::create_dir(&dir).unwrap();
    let path = dir.join("test [Hard].osu");
    fs::write(&path, format!("{MAP}{objects}")).unwrap();
    wav(&dir.join("drum-hitclap5.wav"), 4096);
    (dir, path, dawsu_hitsounding::rules::read_sample_file_name("drum-hitclap5.wav").unwrap())
}

fn opened(scratch: &Scratch, path: &Path) -> Application {
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.to_path_buf());
    app
}

fn draw(app: &mut Application, moment: usize, volume: i32, lanes: &[SampleIdentity]) {
    let hits: Vec<_> = lanes.iter().map(|lane| (lane.clone(), volume)).collect();
    app.doc_session.document.as_mut().unwrap().composer.apply("Draw", |h| h.set_moment_state(MomentId(moment), volume, hits));
}

/// Every hit with its time, lane and volume.
fn shown(app: &Application) -> Vec<(i64, String, i32)> {
    let hits = app.document().unwrap().composer.hitsounds();
    hits.moments().iter().flat_map(|m| m.hits().map(|lane| (m.time().ms() as i64, project::lane_key(lane), m.hit_volume(lane)))).collect()
}

/// The blanks dawsu! made are no sounds the mapper drew, so the timeline has no lane for them.
fn assert_no_lane_for_blanks(app: &Application) {
    let hits = app.document().unwrap().composer.hitsounds();
    for made in ledger(app) {
        let lane = dawsu_hitsounding::rules::read_sample_file_name(&made).unwrap();
        assert!(hits.lane(&lane).is_none() || hits.is_lane_hidden(&lane), "{made} shows as a lane");
    }
}

/// What osu! plays for the hits of the difficulty on disk: a mapset file, or the skin's sound.
fn osu_plays(path: &Path) -> Vec<String> {
    use dawsu_hitsounding::rules::Plays;
    let files = pending::listing(path.parent().unwrap(), &pending::Pending::default()).unwrap();
    let map = dawsu_osu_format::OsuFile::read(fs::read(path).unwrap()).file;
    let mut plays: Vec<_> = dawsu_hitsounding::rules::object_samples(&map, &files)
        .into_iter()
        .map(|sample| match sample.plays {
            Plays::BeatmapFile(name) => name,
            Plays::Skin { lookup_names } => format!("skin {}", lookup_names[1]),
        })
        .filter(|name| name.contains("-hit"))
        .collect();
    plays.sort();
    plays
}

fn count(plays: &[String], start: &str, sound: &str) -> usize {
    plays.iter().filter(|name| name.starts_with(start) && name.contains(sound)).count()
}

#[test]
fn silent_normal_covers_repeats_and_spinners_and_leaves_skin_claps_alone() {
    let scratch = Scratch::new("silent-normal-places");
    let (_, path, clap) =
        one_map(&scratch, "256,192,2000,2,0,L|356:192,2,100,0|0|0,0:0|0:0|0:0,0:0:0:0:\n256,192,4000,12,0,5000,0:0:0:0:\n256,192,6000,1,0,0:0:0:0:\n");
    let mut app = opened(&scratch, &path);
    let at =
        |app: &Application, wanted: fn(Place) -> bool| app.document().unwrap().composer.hitsounds().moments().iter().position(|m| wanted(m.place())).unwrap();
    let repeat = at(&app, |p| matches!(p, Place::SliderNode { node: 1, .. }));
    let spinner = at(&app, |p| matches!(p, Place::SpinnerEnd(_)));
    let circle = at(&app, |p| matches!(p, Place::Circle(_)));
    draw(&mut app, repeat, 80, std::slice::from_ref(&clap));
    draw(&mut app, spinner, 80, std::slice::from_ref(&clap));
    draw(&mut app, circle, 80, &[skin(SampleSet::Drum, Hitsound::Clap)]);
    let drawn = shown(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    let plays = osu_plays(&path);
    assert_eq!((count(&plays, "drum-", "hitclap5"), count(&plays, "soft-", "hitnormal5")), (2, 2), "{plays:?}");
    // The slider itself, its head and end, and the skin clap keep the skin's hitnormal.
    assert_eq!((count(&plays, "skin", "hitclap"), count(&plays, "skin", "hitnormal")), (1, 4), "{plays:?}");
    assert_eq!(ledger(&app), ["soft-hitnormal5.wav"]);
    let bytes = fs::read(&path).unwrap();
    drop(app);
    let mut app = opened(&scratch, &path);
    let custom = |rows: &[(i64, String, i32)]| rows.iter().filter(|row| row.0 != 6000).cloned().collect::<Vec<_>>();
    assert_eq!(custom(&shown(&app)), custom(&drawn));
    assert_no_lane_for_blanks(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[test]
fn silent_normal_keeps_one_blank_through_edits_undo_and_a_switch() {
    let scratch = Scratch::new("silent-normal-edits");
    let (dir, path, clap) = one_map(&scratch, "186,85,1000,1,0,0:0:0:0:\n");
    let other = dir.join("test [Other].osu");
    fs::write(&other, format!("{}256,192,500,1,0,0:0:0:0:\n", MAP.replace("Version:Hard", "Version:Other"))).unwrap();
    let blanks = || fs::read_dir(&dir).unwrap().flatten().filter(|e| fs::read(e.path()).unwrap() == crate::STANDARD_SILENT_WAV).count();
    let before = osu_plays(&path);
    let mut app = opened(&scratch, &path);
    for volume in [80, 60] {
        draw(&mut app, 0, volume, std::slice::from_ref(&clap));
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!((osu_plays(&path), blanks()), (vec!["drum-hitclap5.wav".into(), "soft-hitnormal5.wav".into()], 1));
    }
    let drawn = shown(&app);
    for step in 0..2 {
        assert!(app.doc_session.document.as_mut().unwrap().composer.history.undo());
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(blanks(), 1 - step);
    }
    assert_eq!(osu_plays(&path), before);
    assert!(dir.join("drum-hitclap5.wav").exists());
    for _ in 0..2 {
        assert!(app.doc_session.document.as_mut().unwrap().composer.history.redo());
    }
    save_through_summary(&mut app, scratch.path("backups"));
    let bytes = fs::read(&path).unwrap();
    open(&mut app, other.clone());
    open(&mut app, path.clone());
    assert_eq!(shown(&app), drawn);
    assert_no_lane_for_blanks(&app);
    assert!(!app.is_dirty() && app.warnings().is_empty(), "{:?}", app.warnings());
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!((fs::read(&path).unwrap(), blanks()), (bytes, 1));

    // Another difficulty uses the blank now, so it stays when this one stops using it.
    fs::write(&other, format!("{}256,192,500,1,8,2:3:5:0:\n", MAP.replace("Version:Hard", "Version:Other"))).unwrap();
    draw(&mut app, 0, 80, &[skin(SampleSet::Soft, Hitsound::Normal)]);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!((osu_plays(&path), blanks()), (before, 1));
    assert_eq!(osu_plays(&other), ["drum-hitclap5.wav", "soft-hitnormal5.wav"]);
}

#[test]
fn silent_normal_files_of_another_mapper_are_reused_and_never_claimed() {
    let scratch = Scratch::new("silent-normal-theirs");
    let (dir, path, clap) = one_map(&scratch, "");
    let theirs = crate::sample_checks::silent_wav_44(44100, 2);
    fs::write(dir.join("soft-hitnormal5.wav"), &theirs).unwrap();
    let line = "186,85,1000,1,8,2:3:0:0:";
    let text = format!("{}{line}\n256,192,2000,1,0,3:0:0:0:\n", MAP.replace("4,2,0,80", "4,2,5,80"));
    fs::write(&path, &text).unwrap();
    let before = osu_plays(&path);
    let mut app = opened(&scratch, &path);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    draw(&mut app, 1, 80, std::slice::from_ref(&clap));
    let drawn = shown(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    let out = fs::read_to_string(&path).unwrap();
    assert!(out.contains(line) && out.contains("256,192,2000,1,8,2:3:0:0:"), "{out}");
    assert!(ledger(&app).is_empty(), "{:?}", ledger(&app));
    drop(app);
    let mut app = opened(&scratch, &path);
    assert_eq!(shown(&app), drawn);
    assert!(app.warnings().is_empty(), "a blank is meant to be silent: {:?}", app.warnings());
    draw(&mut app, 1, 80, &[skin(SampleSet::Drum, Hitsound::Normal)]);
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(osu_plays(&path), before);
    assert_eq!(fs::read(dir.join("soft-hitnormal5.wav")).unwrap(), theirs);
}

/// The hit plays the mapper's own file, so a new sound under that name makes no saved mix stale.
#[test]
fn silent_normal_hits_reopen_after_their_sample_is_replaced() {
    let scratch = Scratch::new("silent-normal-replaced");
    let (dir, path, clap) = one_map(&scratch, "186,85,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
    let mut app = opened(&scratch, &path);
    draw(&mut app, 0, 80, std::slice::from_ref(&clap));
    let drawn = shown(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    drop(app);
    wav(&dir.join("drum-hitclap5.wav"), 9000);
    let mut app = opened(&scratch, &path);
    assert_eq!(shown(&app), drawn);
    assert_no_lane_for_blanks(&app);
    assert!(!app.warnings().iter().any(|w| w.contains("Save paused")), "{:?}", app.warnings());
    draw(&mut app, 1, 80, std::slice::from_ref(&clap));
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(osu_plays(&path), ["drum-hitclap5.wav", "drum-hitclap5.wav", "soft-hitnormal5.wav", "soft-hitnormal5.wav"]);
    // A real sound in the blank's place is heard, so that hit is not the one the mapper drew.
    drop(app);
    wav(&dir.join("soft-hitnormal5.wav"), 9000);
    let app = opened(&scratch, &path);
    assert!(app.warnings().iter().any(|w| w.contains("rendered sample or its hit point changed")), "{:?}", app.warnings());
}

#[test]
fn silent_normal_sits_beside_a_mix_of_skin_and_custom_additions() {
    let scratch = Scratch::new("silent-normal-mixed");
    let (dir, path, clap) = one_map(&scratch, "186,85,1000,1,0,0:0:0:0:\n");
    let defaults = scratch.path("skin");
    fs::create_dir(&defaults).unwrap();
    wav(&defaults.join("soft-hitwhistle.wav"), 2048);
    let opened = || {
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.shell.preferences.default_samples = defaults.clone();
        open(&mut app, path.clone());
        app
    };
    let mut app = opened();
    draw(&mut app, 0, 80, &[clap, skin(SampleSet::Soft, Hitsound::Whistle)]);
    let drawn = shown(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    // osu! takes all additions of a hit from one set, so the clap plays from a copy in the skin
    // whistle's set. Nothing is mixed.
    let plays = osu_plays(&path);
    let [whistle, clap, normal] = plays.as_slice() else { panic!("{plays:?}") };
    assert!(whistle == "skin soft-hitwhistle" && clap.starts_with("soft-hitclap") && normal.starts_with("soft-hitnormal"), "{plays:?}");
    assert_eq!(fs::read(dir.join(clap)).unwrap(), fs::read(dir.join("drum-hitclap5.wav")).unwrap());
    assert_eq!(fs::read(dir.join(normal)).unwrap(), crate::STANDARD_SILENT_WAV);
    drop(app);
    let app = opened();
    assert_eq!(shown(&app), drawn);
    assert_no_lane_for_blanks(&app);
}
