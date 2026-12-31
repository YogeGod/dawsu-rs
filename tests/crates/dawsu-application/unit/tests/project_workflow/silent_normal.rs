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

/// The volumes of the first slider's start and of the slider itself.
fn slider_volumes(app: &Application) -> (i32, i32) {
    let hits = app.document().unwrap().composer.hitsounds();
    (hits.moment(MomentId(0)).volume(), hits.bodies()[0].volume())
}

/// What a recovery copy brings back after one more edit, on the last hit.
fn recovered(mut app: Application) -> Application {
    let last = app.document().unwrap().composer.hitsounds().moments().len() - 1;
    draw(&mut app, last, 33, &[skin(SampleSet::Soft, Hitsound::Normal)]);
    restored_copy(&mut app)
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
pub(super) fn osu_plays(path: &Path) -> Vec<String> {
    use dawsu_hitsounding::rules::Plays;
    let files = pending::listing(path.parent().unwrap(), &pending::Pending::default()).unwrap();
    let map = dawsu_osu_format::OsuFile::read(fs::read(path).unwrap()).file;
    let mut plays: Vec<_> = dawsu_hitsounding::rules::object_samples(&map, &files)
        .into_iter()
        .map(|sample| match sample.plays {
            Plays::BeatmapFile(name) => name,
            Plays::Skin { lookup_names } => format!("skin {}", lookup_names[1]),
        })
        .filter(|name| name.to_ascii_lowercase().contains("-hit"))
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
fn silent_normal_on_a_slider_start_saves_the_slider_volume_too() {
    let scratch = Scratch::new("silent-normal-slider-volume");
    let (_, path, clap) = one_map(&scratch, "256,192,2000,2,0,L|356:192,1,100,0|0,0:0|0:0,0:0:0:0:\n256,192,6000,1,0,0:0:0:0:\n");
    let mut app = opened(&scratch, &path);
    app.doc_session.document.as_mut().unwrap().composer.apply("Quieter slider", |hits| {
        hits.set_body_volume(0, 40);
        hits.set_moment_state(MomentId(0), 40, [(clap.clone(), 40)]);
    });
    let drawn = shown(&app);
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(app.output_problems().is_empty(), "nothing is left out of the difficulty");
    let plays = osu_plays(&path);
    // The slider itself reads the line of its start, but osu! plays hitnormals only at its ends.
    assert_eq!((count(&plays, "drum-", "hitclap5"), count(&plays, "soft-", "hitnormal5")), (1, 2), "{plays:?}");
    let bytes = fs::read(&path).unwrap();

    // A recovery copy taken after that Save makes the same difficulty again.
    assert_eq!(slider_volumes(&recovered(app)), (40, 40));

    let mut app = opened(&scratch, &path);
    drop_unsaved(&mut app);
    assert_eq!((shown(&app), slider_volumes(&app)), (drawn, (40, 40)));
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(fs::read(&path).unwrap(), bytes);
    // So does one taken after a Save that found the blank and the clap already in place.
    assert_eq!(slider_volumes(&recovered(app)), (40, 40));
}

#[test]
fn silent_normal_already_on_a_slider_start_lets_the_slider_take_another_volume() {
    let scratch = Scratch::new("silent-normal-slider-in-place");
    let (dir, path, _) = one_map(&scratch, "");
    fs::write(dir.join("soft-hitnormal5.wav"), crate::STANDARD_SILENT_WAV).unwrap();
    let slider = "256,192,2000,2,0,L|356:192,1,100,8|0,2:3|2:0,0:0:0:0:\n256,192,6000,1,0,0:0:0:0:\n";
    fs::write(&path, format!("{}{slider}", MAP.replace("4,2,0,80", "4,2,5,80"))).unwrap();
    let mut app = opened(&scratch, &path);
    // Without the mapper's own blank the start needs one again, and that is what it has already.
    app.doc_session.document.as_mut().unwrap().composer.apply("Quieter slider", |hits| {
        let blank = dawsu_hitsounding::rules::read_sample_file_name("soft-hitnormal5.wav").unwrap();
        assert!(hits.moment(MomentId(0)).has_hit(&blank));
        hits.remove_hit(MomentId(0), &blank);
        hits.set_body_volume(0, 40);
        hits.set_volume(MomentId(0), 80);
    });
    save_through_summary(&mut app, scratch.path("backups"));
    assert!(app.output_problems().is_empty(), "nothing is left out of the difficulty");
    assert_eq!(slider_volumes(&recovered(app)), (80, 40));
    let mut app = opened(&scratch, &path);
    drop_unsaved(&mut app);
    assert_eq!(slider_volumes(&app), (80, 40));
    assert_eq!(count(&osu_plays(&path), "drum-", "hitclap5"), 1);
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
    let text = format!("{}{line}\n256,192,2000,1,0,2:0:0:0:\n", MAP.replace("4,2,0,80", "4,2,5,80"));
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
    draw(&mut app, 1, 80, &[dawsu_hitsounding::rules::read_sample_file_name("soft-hitnormal5.wav").unwrap()]);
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

/// Previews and runs an Export; gives how many sound files it uses and how many copies of default
/// sounds it asks about, or what went wrong.
pub(super) fn export(app: &mut Application, scratch: &Scratch, options: crate::ExportOptions) -> Result<(usize, usize), String> {
    let id = app.request_export_preview(options)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        app.poll();
        let status = app.export_status();
        if !status.running && !status.waiting {
            break status.error.map_or(Ok(()), |error| Err(error.to_string()))?;
        }
        assert!(std::time::Instant::now() < deadline, "the preview did not finish");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let files = app.export_status().preview.map_or((0, 0), |preview| (preview.plan.mix_paths().count(), preview.default_copies.len()));
    app.run_export_in(id, scratch.path("backups"))?;
    while app.is_busy() {
        app.poll();
        assert!(std::time::Instant::now() < deadline, "the export did not finish");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    app.export_status().write_error.map_or(Ok(files), |error| Err(error.to_string()))
}

pub(super) fn to(targets: &[&PathBuf]) -> crate::ExportOptions {
    crate::ExportOptions { targets: targets.iter().map(|path| path.canonicalize().unwrap()).collect(), base: false, ..Default::default() }
}

/// The names of the sound files in the mapset.
fn sounds(dir: &Path) -> Vec<String> {
    let mut names = pending::listing(dir, &pending::Pending::default()).unwrap();
    names.retain(|name| !name.ends_with(".osu"));
    names.sort();
    names
}

/// The other difficulties of a mapset nearly always use the same numbers: a new blank there is
/// fine as long as none of them plays that hitnormal from the skin.
#[test]
fn silent_normal_export_adds_a_blank_at_an_index_the_other_difficulties_use() {
    for base in [false, true] {
        let scratch = Scratch::new("silent-normal-export");
        let (dir, path, clap) = one_map(&scratch, "186,85,1000,1,0,0:0:0:0:\n");
        wav(&dir.join("drum-hitnormal5.wav"), 4096);
        let sibling = format!("{MAP}256,192,500,1,8,3:3:5:0:\n");
        fs::write(dir.join("sibling.osu"), &sibling).unwrap();
        let target = dir.join("target.osu");
        fs::write(&target, format!("{MAP}100,100,1000,1,0,3:3:5:0:\n")).unwrap();
        let mut app = opened(&scratch, &path);
        draw(&mut app, 0, 80, std::slice::from_ref(&clap));
        export(&mut app, &scratch, crate::ExportOptions { base, ..to(&[&target]) }).unwrap();
        let out = fs::read_to_string(&target).unwrap();
        assert_eq!(osu_plays(&target), ["drum-hitclap5.wav", "soft-hitnormal5.wav"], "{out}");
        assert_eq!(sounds(&dir), ["drum-hitclap5.wav", "drum-hitnormal5.wav", "soft-hitnormal5.wav"]);
        assert_eq!(fs::read(dir.join("soft-hitnormal5.wav")).unwrap(), crate::STANDARD_SILENT_WAV);
        assert_eq!(fs::read_to_string(dir.join("sibling.osu")).unwrap(), sibling);
    }
}

/// Whistles, finishes and claps of the player's skin need no file, also at a number without one,
/// and no green line: the object just before the hit leaves no room for one.
#[test]
fn silent_normal_export_writes_no_file_for_a_skin_whistle() {
    for index in [0, 1, 5] {
        let scratch = Scratch::new("silent-normal-skin-whistle");
        let dir = scratch.path("map");
        fs::create_dir(&dir).unwrap();
        let map = MAP.replace("4,2,0,80", &format!("4,2,{index},80"));
        let (path, target) = (dir.join("test [Hard].osu"), dir.join("target.osu"));
        fs::write(&path, format!("{map}186,85,1000,1,2,0:0:0:0:\n")).unwrap();
        fs::write(&target, format!("{map}200,100,997,1,0,0:0:0:0:\n100,100,1000,1,0,0:0:0:0:\n")).unwrap();
        let defaults = scratch.path("skin");
        fs::create_dir(&defaults).unwrap();
        wav(&defaults.join("soft-hitwhistle.wav"), 2048);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.shell.preferences.default_samples = defaults;
        open(&mut app, path);
        let whistle = app.document().unwrap().composer.hitsounds().moments()[0].hits().find(|lane| project::lane_key(lane).contains("whistle")).cloned();
        draw(&mut app, 0, 80, &[whistle.unwrap()]);
        assert_eq!(export(&mut app, &scratch, to(&[&target])), Ok((0, 0)), "index {index}");
        assert_eq!(sounds(&dir), Vec::<String>::new(), "index {index}");
        let plays: Vec<_> = osu_plays(&target).iter().map(|name| name.trim_end_matches('5').to_owned()).collect();
        assert_eq!(plays, ["skin soft-hitnormal", "skin soft-hitnormal", "skin soft-hitwhistle"], "index {index}");
        let out = fs::read_to_string(&target).unwrap();
        assert!(out.replace('\r', "").contains(&format!("[TimingPoints]\n0,500,4,2,{index},80,1,0\n[HitObjects]\n")), "{out}");
    }
}

/// A skin hitnormal beside an addition at index 1 is written at index 1 too. It is not on the disk
/// yet, and the blank for the next difficulty must not take its place.
#[test]
fn silent_normal_export_keeps_a_skin_hitnormal_beside_an_addition_at_index_1() {
    use dawsu_foundation::{Hitsound, SampleSet, Sound};
    let scratch = Scratch::new("silent-normal-beside-one");
    let dir = scratch.path("map");
    fs::create_dir(&dir).unwrap();
    wav(&dir.join("drum-hitclap.wav"), 4096);
    let map = MAP.replace("4,2,0,80", "4,2,1,80");
    let (path, easy, hard) = (dir.join("test [Hard].osu"), dir.join("easy.osu"), dir.join("hard.osu"));
    fs::write(&path, format!("{map}186,85,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n")).unwrap();
    fs::write(&easy, format!("{map}100,100,1000,1,0,0:0:0:0:\n")).unwrap();
    fs::write(&hard, format!("{map}100,100,2000,1,0,0:0:0:0:\n")).unwrap();
    // The other two sets are taken, so only drum-hitnormal.wav is left for a blank.
    fs::write(dir.join("other.osu"), format!("{map}256,192,500,1,0,1:0:1:0:\n")).unwrap();
    let mut app = opened(&scratch, &path);
    let drum = |sound, index| SampleIdentity::Standard { set: SampleSet::Drum, sound: Sound::Hit(sound), index: dawsu_foundation::CustomIndex::new(index) };
    draw(&mut app, 0, 80, &[drum(Hitsound::Normal, 0), drum(Hitsound::Whistle, 1)]);
    draw(&mut app, 1, 80, &[drum(Hitsound::Clap, 1)]);
    export(&mut app, &scratch, to(&[&easy, &hard])).unwrap();
    assert_eq!(osu_plays(&easy), ["skin drum-hitnormal", "skin drum-hitwhistle"], "{:?}", sounds(&dir));
}

#[test]
fn silent_normal_blank_with_capitals_in_its_name_is_used_once() {
    let scratch = Scratch::new("silent-normal-capitals");
    let (dir, path, clap) = one_map(&scratch, "186,85,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
    fs::write(dir.join("Soft-HitNormal5.wav"), crate::STANDARD_SILENT_WAV).unwrap();
    let target = dir.join("target.osu");
    fs::write(&target, format!("{MAP}100,100,1000,1,0,0:0:0:0:\n100,100,2000,1,0,0:0:0:0:\n")).unwrap();
    let mut app = opened(&scratch, &path);
    for moment in [0, 1] {
        draw(&mut app, moment, 80, std::slice::from_ref(&clap));
    }
    assert_eq!(export(&mut app, &scratch, to(&[&target])), Ok((1, 0)));
    assert_eq!(sounds(&dir), ["Soft-HitNormal5.wav", "drum-hitclap5.wav"]);
    assert_eq!(count(&osu_plays(&target), "Soft", "HitNormal5"), 2);
}

/// Without its file the hit plays the skin, which the mapper did not draw: dawsu! says so.
#[test]
fn silent_normal_hit_with_a_deleted_sample_is_not_reopened_as_replaced() {
    let scratch = Scratch::new("silent-normal-deleted");
    let (dir, path, clap) = one_map(&scratch, "186,85,1000,1,0,0:0:0:0:\n");
    let defaults = scratch.path("skin");
    fs::create_dir(&defaults).unwrap();
    wav(&defaults.join("drum-hitclap.wav"), 2048);
    let mut app = opened(&scratch, &path);
    draw(&mut app, 0, 80, std::slice::from_ref(&clap));
    save_through_summary(&mut app, scratch.path("backups"));
    drop(app);
    fs::remove_file(dir.join("drum-hitclap5.wav")).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    app.shell.preferences.default_samples = defaults;
    open(&mut app, path);
    assert!(app.warnings().iter().any(|w| w.contains("original sample changed")), "{:?}", app.warnings());
}

#[test]
fn silent_normal_copy_hitsounds_adds_the_blank_as_export_does() {
    for number in ["", "5"] {
        let scratch = Scratch::new("silent-normal-copy");
        let (dir, path, _) = one_map(&scratch, "186,85,1000,1,0,0:0:0:0:\n");
        let target = dir.join("target.osu");
        fs::write(&target, format!("{MAP}100,100,1000,1,0,0:0:0:0:\n")).unwrap();
        let clap = format!("drum-hitclap{number}.wav");
        wav(&dir.join(&clap), 4096);
        let mut app = opened(&scratch, &path);
        draw(&mut app, 0, 80, &[dawsu_hitsounding::rules::read_sample_file_name(&clap).unwrap()]);
        app.copy_hitsounds(to(&[&target]).targets, Default::default());
        while app.is_busy() {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let plan = app.save_export.output_review.as_ref().unwrap_or_else(|| panic!("{:?}", app.shell.error));
        let made: Vec<_> = plan.mix_paths().map(|path| path.file_name().unwrap().to_str().unwrap().to_owned()).collect();
        assert_eq!(made, [format!("soft-hitnormal{number}.wav")]);
    }
}

/// The blank beside a sound without a number has none either. A hit at that number that is heard
/// from the skin keeps its sound.
#[test]
fn silent_normal_export_adds_a_blank_beside_a_sound_without_a_number() {
    for (base, skin_kick) in [(false, false), (true, false), (false, true), (true, true)] {
        let scratch = Scratch::new("silent-normal-no-number");
        let (dir, path, _) = one_map(&scratch, "186,85,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
        wav(&dir.join("drum-hitclap.wav"), 4096);
        let (easy, hard) = (dir.join("easy.osu"), dir.join("hard.osu"));
        let second = if skin_kick { "100,100,2000,1,0,0:0:0:0:\n" } else { "" };
        for target in [&easy, &hard] {
            fs::write(target, format!("{MAP}100,100,1000,1,0,0:0:0:0:\n{second}")).unwrap();
        }
        let mut app = opened(&scratch, &path);
        draw(&mut app, 0, 80, &[dawsu_hitsounding::rules::read_sample_file_name("drum-hitclap.wav").unwrap()]);
        if skin_kick {
            draw(&mut app, 1, 80, &[dawsu_hitsounding::rules::read_sample_file_name("soft-hitnormal.wav").unwrap()]);
        }
        export(&mut app, &scratch, crate::ExportOptions { base, ..to(&[&easy, &hard]) }).unwrap();
        let mut expected = vec!["drum-hitclap.wav", if skin_kick { "normal-hitnormal.wav" } else { "soft-hitnormal.wav" }];
        let blank = expected[1];
        expected.extend(skin_kick.then_some("skin soft-hitnormal"));
        assert_eq!([osu_plays(&easy), osu_plays(&hard)], [expected.clone(), expected], "base {base}");
        assert_eq!(fs::read(dir.join(blank)).unwrap(), crate::STANDARD_SILENT_WAV);
    }
}

/// One target needs a blank, another plays that hitnormal from the skin, and neither is saved yet.
#[test]
fn silent_normal_export_to_two_difficulties_keeps_the_skin_hitnormal_of_the_other() {
    let scratch = Scratch::new("silent-normal-two-targets");
    let (dir, path, clap) = one_map(&scratch, "186,85,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
    let (easy, hard) = (dir.join("easy.osu"), dir.join("hard.osu"));
    fs::write(&easy, format!("{MAP}100,100,1000,1,0,0:0:0:0:\n")).unwrap();
    fs::write(&hard, format!("{MAP}100,100,2000,1,0,0:0:0:0:\n")).unwrap();
    let mut app = opened(&scratch, &path);
    draw(&mut app, 0, 80, std::slice::from_ref(&clap));
    let kick = dawsu_hitsounding::rules::read_sample_file_name("soft-hitnormal5.wav").unwrap();
    draw(&mut app, 1, 80, &[kick, clap]);
    export(&mut app, &scratch, to(&[&easy, &hard])).unwrap();
    assert_eq!(osu_plays(&hard), ["drum-hitclap5.wav", "skin soft-hitnormal"]);
    assert_eq!(osu_plays(&easy), ["drum-hitclap5.wav", "normal-hitnormal5.wav"]);
    assert_eq!(fs::read(dir.join("normal-hitnormal5.wav")).unwrap(), crate::STANDARD_SILENT_WAV);
}

/// Export clears a hit without a match to the hitnormal of the open difficulty's timing line. That
/// one comes from the skin here, and no difficulty on the disk plays it yet.
#[test]
fn silent_normal_export_keeps_a_skin_hitnormal_that_the_export_itself_makes() {
    for base in [false, true] {
        let scratch = Scratch::new("silent-normal-cleared");
        let dir = scratch.path("map");
        fs::create_dir(&dir).unwrap();
        for name in ["drum-hitclap5.wav", "drum-hitnormal5.wav"] {
            wav(&dir.join(name), 4096);
        }
        let (path, easy, hard) = (dir.join("test [Hard].osu"), dir.join("easy.osu"), dir.join("hard.osu"));
        fs::write(&path, format!("{}186,85,1000,1,8,3:3:5:80:\n", MAP.replace("4,2,0,80", "4,2,5,80"))).unwrap();
        fs::write(&easy, format!("{MAP}100,100,1000,1,0,0:0:0:0:\n")).unwrap();
        fs::write(&hard, format!("{MAP}100,100,2000,1,0,0:0:0:0:\n")).unwrap();
        let mut app = opened(&scratch, &path);
        let clap = dawsu_hitsounding::rules::read_sample_file_name("drum-hitclap5.wav").unwrap();
        draw(&mut app, 0, 80, std::slice::from_ref(&clap));
        let targets = if base { to(&[&hard]) } else { to(&[&easy, &hard]) };
        export(&mut app, &scratch, crate::ExportOptions { base, ..targets }).unwrap();
        assert_eq!(osu_plays(&hard), ["skin soft-hitnormal"], "base {base}");
        assert_eq!(sounds(&dir), ["drum-hitclap5.wav", "drum-hitnormal5.wav", "normal-hitnormal5.wav"], "base {base}");
        if !base {
            assert_eq!(osu_plays(&easy), ["drum-hitclap5.wav", "normal-hitnormal5.wav"]);
        }
    }
}

/// A mix for the next difficulty takes its own index, not the one of the mapper's clap, also when
/// the blank there is the mapper's.
#[test]
fn silent_normal_export_puts_no_mix_at_the_index_of_a_blank_beside_the_mappers_sound() {
    for (base, blank) in [(false, false), (false, true), (true, false), (true, true)] {
        let scratch = Scratch::new("silent-normal-packing");
        let (dir, path, clap) = one_map(&scratch, "186,85,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n");
        for name in ["soft-hitwhistle3.wav", "drum-hitwhistle4.wav"] {
            wav(&dir.join(name), 4096);
        }
        if blank {
            fs::write(dir.join("soft-hitnormal5.wav"), crate::sample_checks::silent_wav_44(48_000, 2)).unwrap();
        }
        let (easy, hard) = (dir.join("easy.osu"), dir.join("hard.osu"));
        fs::write(&easy, format!("{MAP}100,100,1000,1,0,0:0:0:0:\n")).unwrap();
        fs::write(&hard, format!("{MAP}100,100,2000,1,0,0:0:0:0:\n")).unwrap();
        let mut app = opened(&scratch, &path);
        draw(&mut app, 0, 80, std::slice::from_ref(&clap));
        let whistles = ["soft-hitwhistle3.wav", "drum-hitwhistle4.wav"].map(|name| dawsu_hitsounding::rules::read_sample_file_name(name).unwrap());
        draw(&mut app, 1, 80, &whistles);
        let targets = if base { to(&[&hard]) } else { to(&[&easy, &hard]) };
        export(&mut app, &scratch, crate::ExportOptions { base, ..targets }).unwrap();
        let at_five: Vec<_> = sounds(&dir).into_iter().filter(|name| name.contains("5.")).collect();
        assert_eq!(at_five, ["drum-hitclap5.wav", "soft-hitnormal5.wav"], "base {base}, blank {blank}");
        let plays = osu_plays(&hard);
        assert!(plays.len() == 2 && plays.iter().all(|name| !name.starts_with("skin")), "the mix and its blank: {plays:?}");
    }
}

/// osu!lazer plays a file of the Gameplay folder before the one beside the difficulty.
#[test]
fn silent_normal_does_not_trust_a_blank_that_the_gameplay_folder_hides() {
    let scratch = Scratch::new("silent-normal-gameplay");
    let (dir, path, clap) = one_map(&scratch, "186,85,1000,1,0,0:0:0:0:\n");
    fs::write(dir.join("soft-hitnormal5.wav"), crate::STANDARD_SILENT_WAV).unwrap();
    fs::create_dir(dir.join("Gameplay")).unwrap();
    wav(&dir.join("Gameplay/soft-hitnormal5.wav"), 4096);
    let mut app = opened(&scratch, &path);
    draw(&mut app, 0, 80, std::slice::from_ref(&clap));
    save_through_summary(&mut app, scratch.path("backups"));
    let plays = osu_plays(&path);
    assert_eq!(plays, ["drum-hitclap5.wav", "normal-hitnormal5.wav"]);
    assert_eq!(fs::read(dir.join("normal-hitnormal5.wav")).unwrap(), crate::STANDARD_SILENT_WAV);
}

fn save_unused_kick(scratch: &Scratch, sibling: &Path) {
    let mut other = opened(scratch, sibling);
    let kit = r#"{"Id":"da570001-0000-4000-8000-000000000001","Name":"Kit","Rows":[
        {"Id":"da570002-0000-4000-8000-000000000001","Name":"Kick","LaneKey":"Skin|soft-hitnormal5"}
    ]}"#;
    other.set_saved_drum_map(Some(kit.into()), Some(true));
    save_through_summary(&mut other, scratch.path("other-backups"));
    let lane = standard(SampleSet::Soft, Hitsound::Normal, 5);
    assert!(stored(&other).saved_kit_lanes().contains(&lane));
}

fn protect_unused_skin(exporting: bool, selected: bool) {
    let scratch = Scratch::new("blank-unused-skin");
    let (dir, path, clap) = one_map(&scratch, "186,85,1000,1,0,0:0:0:0:\n");
    wav(&dir.join("drum-hitnormal5.wav"), 4096);
    let sibling = dir.join("sibling.osu");
    fs::write(&sibling, format!("{MAP}256,192,1000,1,8,3:3:5:0:\n")).unwrap();
    save_unused_kick(&scratch, &sibling);

    let target = if selected {
        sibling.clone()
    } else if exporting {
        let target = dir.join("target.osu");
        fs::write(&target, format!("{MAP}100,100,1000,1,0,3:3:5:0:\n")).unwrap();
        target
    } else {
        path.clone()
    };
    let mut app = opened(&scratch, &path);
    draw(&mut app, 0, 80, &[clap]);
    if exporting {
        export(&mut app, &scratch, to(&[&target])).unwrap();
    } else {
        save_through_summary(&mut app, scratch.path("backups"));
    }
    assert_eq!(osu_plays(&target), ["drum-hitclap5.wav", "normal-hitnormal5.wav"]);
    assert_eq!(fs::read(dir.join("normal-hitnormal5.wav")).unwrap(), crate::STANDARD_SILENT_WAV);
    drop(app);
    let other = opened(&scratch, &sibling);
    let lane = standard(SampleSet::Soft, Hitsound::Normal, 5);
    assert!(stored(&other).saved_kit_lanes().contains(&lane));
    assert_eq!(other.document().unwrap().composer.hitsounds().lane(&lane).unwrap().source, dawsu_hitsounding::LaneSource::Skin);
    let files = sounds(&dir);
    let folder = dawsu_osu_format::FolderIndex::new(&files);
    assert!(dawsu_hitsounding::rules::standard_plays_skin(&folder, SampleSet::Soft, Hitsound::Normal, 5), "{files:?}");
}

#[test]
fn generated_blank_preserves_unused_skin_save() {
    protect_unused_skin(false, false);
}

#[test]
fn generated_blank_preserves_unused_skin_export() {
    protect_unused_skin(true, false);
}

#[test]
fn generated_blank_preserves_unused_skin_selected_export() {
    protect_unused_skin(true, true);
}

#[test]
fn generated_blank_preserves_unused_skin_saved_after_preview() {
    let scratch = Scratch::new("blank-new-kit");
    let (dir, path, clap) = one_map(&scratch, "186,85,1000,1,0,0:0:0:0:\n");
    wav(&dir.join("drum-hitnormal5.wav"), 4096);
    let target = dir.join("sibling.osu");
    fs::write(&target, format!("{MAP}256,192,1000,1,8,3:3:5:0:\n")).unwrap();
    let mut app = opened(&scratch, &path);
    draw(&mut app, 0, 80, &[clap]);
    app.request_export_preview(to(&[&target])).unwrap();
    until(&mut app, "preview", |app| !app.export_status().running && !app.export_status().waiting);
    let plan = &app.export_status().preview.unwrap().plan;
    assert!(plan.mix_paths().any(|path| path.ends_with("soft-hitnormal5.wav")));
    save_unused_kick(&scratch, &target);
    let before = fs::read(&target).unwrap();
    let error = plan.apply(&scratch.path("backups"), &|| false).unwrap_err();
    assert!(error.contains("sibling.osu") && error.contains("soft-hitnormal5.wav"), "{error}");
    assert_eq!(fs::read(&target).unwrap(), before);
    assert!(!dir.join("soft-hitnormal5.wav").exists());
}

fn protect_active_skin(exporting: bool) {
    use crate::drum_view::DrumView;
    use dawsu_hitsounding::drum_kit::{DrumKit, KitLane, encode};
    let scratch = Scratch::new("blank-active-skin");
    let (dir, path, clap) = one_map(&scratch, "186,85,1000,1,0,0:0:0:0:\n");
    wav(&dir.join("drum-hitnormal5.wav"), 4096);
    let target = dir.join("target.osu");
    if exporting {
        fs::write(&target, format!("{MAP}100,100,1000,1,0,3:3:5:0:\n")).unwrap();
    }
    let mut app = opened(&scratch, &path);
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    let lane = standard(SampleSet::Soft, Hitsound::Normal, 5);
    let json = r#"{"Id":"da570001-0000-4000-8000-000000000001","Name":"Kit","Rows":[
        {"Id":"da570002-0000-4000-8000-000000000001","Name":"Kick","LaneKey":"Skin|soft-hitnormal5"}
    ]}"#;
    let map = dawsu_hitsounding::drums::read_dawsudrum(json).unwrap();
    let binding = KitLane { identity: lane.clone(), slot: None, file: None };
    let kit = DrumKit {
        name: "Skin".into(),
        lanes: [(map.rows[0].id.clone(), binding)].into(),
        map,
        audio: Default::default(),
        defaults: Default::default(),
        silent_by_drum: false,
        silent_rows: Default::default(),
    };
    let file = scratch.path("skin.dawsukit");
    fs::write(&file, encode(&kit).unwrap()).unwrap();
    app.open_drum_kit(&drums, file).unwrap();
    for confirm in [false, true] {
        if confirm {
            app.confirm_drum_kit(&drums).unwrap();
        }
        until(&mut app, "kit", |app| {
            app.poll_drum_kit(&mut drums);
            !app.drum_kit_busy()
        });
        if let Some(result) = app.take_drum_kit_result() {
            result.unwrap();
        }
    }
    assert!(app.document().unwrap().kit_lanes().contains(&lane));
    assert!(!stored(&app).saved_kit_lanes().contains(&lane));
    draw(&mut app, 0, 80, &[clap]);
    if exporting {
        export(&mut app, &scratch, to(&[&target])).unwrap();
        assert_eq!(osu_plays(&target), ["drum-hitclap5.wav", "normal-hitnormal5.wav"]);
    }
    save_through_summary(&mut app, scratch.path("backups"));
    assert_eq!(osu_plays(&path), ["drum-hitclap5.wav", "normal-hitnormal5.wav"]);
    assert!(!dir.join("soft-hitnormal5.wav").exists());
    drop(app);
    let reopened = opened(&scratch, &path);
    assert!(stored(&reopened).saved_kit_lanes().contains(&lane));
    assert_eq!(reopened.document().unwrap().composer.hitsounds().lane(&lane).unwrap().source, dawsu_hitsounding::LaneSource::Skin);
}

#[test]
fn generated_blank_preserves_active_skin_first_save() {
    protect_active_skin(false);
}

#[test]
fn generated_blank_preserves_active_skin_export_before_save() {
    protect_active_skin(true);
}
