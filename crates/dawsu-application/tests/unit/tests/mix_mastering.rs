//! Save's mix files follow the osu! Ranking Criteria (owner decisions 2026-12-10): no clipping, the
//! 44-byte blank for silence, each file's own leading silence trimmed, and a warning (never a
//! refusal) for what mastering could not fix.
#![allow(clippy::disallowed_methods)] // Lists scratch mapset folders.

use super::*;
use dawsu_export::mixdown::encode_wav16;
use dawsu_hitsounding::index_packing::STANDARD_SILENT_WAV;

const MAP: &[u8] = b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";

/// A 48 kHz stereo 1 kHz sine of `frames` frames at `level`, after `quiet` frames at 1%.
fn sound(quiet: usize, frames: usize, level: f32) -> Vec<u8> {
    let mut pcm = vec![0.01; quiet * 2];
    pcm.extend((0..frames * 2).map(|i| level * (2.0 * std::f32::consts::PI * (i / 2) as f32 / 48.0).sin()));
    encode_wav16(&pcm).unwrap()
}

fn hitnormal(set: SampleSet) -> SampleIdentity {
    SampleIdentity::Standard { set, sound: Sound::Hit(Hitsound::Normal), index: dawsu_foundation::CustomIndex::new(3) }
}

/// Opens a copied map whose circle at 1000 ms holds the two hitnormal files, and saves it.
fn save_two_hitnormals(scratch: &Scratch, normal: Vec<u8>, soft: Vec<u8>) -> Application {
    let path = scratch.path("a.osu");
    std::fs::write(&path, MAP).unwrap();
    std::fs::write(scratch.path("normal-hitnormal3.wav"), normal).unwrap();
    std::fs::write(scratch.path("soft-hitnormal3.wav"), soft).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("sessions"));
    open(&mut app, path);
    let layers = [(hitnormal(SampleSet::Normal), 70), (hitnormal(SampleSet::Soft), 70)];
    app.doc_session.document.as_mut().unwrap().composer.apply("Hits", |hits| hits.set_moment_state(dawsu_hitsounding::MomentId(0), 70, layers.iter().cloned()));
    app.save_with_backups(scratch.path("backups"));
    wait_save(&mut app);
    app
}

fn wait_save(app: &mut Application) {
    wait(app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
}

#[test]
fn a_mixed_skin_hitnormal_makes_up_the_slider_head_without_changing_the_body_or_the_edit() {
    let scratch = Scratch::new("mixed-skin-slider-head");
    let map = scratch.path("mapset/Aleph.osu");
    let defaults = scratch.path("skin");
    std::fs::create_dir(map.parent().unwrap()).unwrap();
    std::fs::create_dir(&defaults).unwrap();
    std::fs::write(
        &map,
        concat!(
            "osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\n",
            "[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n",
            "100,100,1000,2,0,L|240:100,1,140,0|0,0:0|0:0,0:0:0:0:\n",
            "256,192,3000,1,0,0:0:0:0:\n",
        ),
    )
    .unwrap();
    std::fs::write(defaults.join("normal-hitnormal.wav"), sound(0, 4800, 0.8)).unwrap();
    std::fs::write(map.with_file_name("kick.wav"), sound(0, 4800, 0.8)).unwrap();
    let opened = || {
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.shell.preferences.default_samples = defaults.clone();
        open(&mut app, map.clone());
        app
    };
    let kick = SampleIdentity::File("kick.wav".into());
    let mut app = opened();
    app.doc_session.document.as_mut().unwrap().composer.apply("Add kick", |hits| {
        hits.add_hit_with_volume(dawsu_hitsounding::MomentId(0), kick.clone(), 40);
    });
    app.save_with_backups(scratch.path("backups"));
    wait_save(&mut app);
    assert!(!app.is_dirty());
    drop(app);

    let written = Document::read(&map).unwrap();
    let hits = written.composer.hitsounds();
    assert_eq!(hits.moments()[0].volume(), 91, "level of the rendered file at the head");
    assert_eq!(hits.bodies()[0].volume(), 70);
    assert_eq!(hits.moments()[1].volume(), 70, "slider end");
    assert_eq!(hits.moments()[2].volume(), 70, "next circle");
    let saved = std::fs::read(&map).unwrap();
    let mut reopened = opened();
    let head = &reopened.document().unwrap().composer.hitsounds().moments()[0];
    assert_eq!(head.hits().count(), 2);
    assert_eq!(head.hit_volume(&kick), 40);
    assert_eq!(head.hit_volume(head.hits().find(|lane| **lane != kick).unwrap()), 70);
    reopened.save_with_backups(scratch.path("backups"));
    wait_save(&mut reopened);
    assert_eq!(std::fs::read(&map).unwrap(), saved);
}

/// Older builds wrote the same WAV at the inherited 70%. HS rebuilds this circle
/// on every Save because two editable times share its file millisecond.
#[test]
fn an_unchanged_split_hs_mix_keeps_its_saved_level_beside_a_new_mix_with_the_same_layers() {
    use dawsu_foundation::{CustomIndex, SongTime, digest::sha256_hex};
    use std::fs;

    let scratch = Scratch::new("hs-previous-mixed-level");
    let map = scratch.path("mapset/Example [Hitsounds].osu");
    let data = scratch.path("data");
    let defaults = scratch.path("skin");
    fs::create_dir(map.parent().unwrap()).unwrap();
    fs::create_dir(&defaults).unwrap();
    fs::write(&map, b"osu file format v14\r\n[General]\r\nMode:0\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n[HitObjects]\r\n").unwrap();
    fs::write(defaults.join("normal-hitnormal.wav"), sound(0, 4800, 0.8)).unwrap();
    // A shorter kick makes a change in its relative level audible after peak limiting.
    fs::write(map.with_file_name("kick.wav"), sound(0, 2400, 0.8)).unwrap();
    let opened = || {
        let mut app = Application::headless_with_projects(data.clone());
        app.shell.preferences.default_samples = defaults.clone();
        open(&mut app, map.clone());
        app
    };
    let draw = |app: &mut Application, at: f64| {
        app.doc_session.document.as_mut().unwrap().composer.apply("Two close hits", |hits| {
            let a = hits.add_moment(SongTime::from_ms(at), 70);
            hits.add_hit(a, SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(0) });
            let b = hits.add_moment(SongTime::from_ms(at + 0.2), 40);
            hits.add_hit(b, SampleIdentity::File("kick.wav".into()));
        });
    };
    let save = |app: &mut Application| {
        app.save_with_backups(scratch.path("backups"));
        wait_save(app);
        assert!(!app.is_dirty());
    };
    let mut app = opened();
    app.set_hs_mode(true);
    draw(&mut app, 1000.0);
    save(&mut app);
    drop(app);

    // Recreate a verified project from before compensation for a baked-in skin sound.
    let previous = fs::read_to_string(&map).unwrap().replace("1:0:2:91:", "1:0:2:0:");
    assert!(previous.contains("1:0:2:0:"), "{previous}");
    let path = data.join("projects").join(format!("{}.json", crate::project::path_digest(&map.canonicalize().unwrap())));
    let mut project: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let digest = serde_json::Value::from(sha256_hex(previous.as_bytes()));
    let settings = &mut project["settings"];
    settings["hs_circle_ownership"]["map_digest"] = digest.clone();
    let current = &mut settings["gain_recovery"]["current"];
    current["map_digest"] = digest.clone();
    current["split_ownership"]["map_digest"] = digest;
    current["moments"][0]["output"][0]["volume"] = 70.into();
    fs::write(&map, &previous).unwrap();
    fs::write(path, serde_json::to_vec(&project).unwrap()).unwrap();
    let mut app = opened();
    save(&mut app);
    assert_eq!(fs::read_to_string(&map).unwrap(), previous);

    draw(&mut app, 2000.0);
    save(&mut app);
    drop(app);
    let disk = Document::read(&map).unwrap();
    let moments = disk.composer.hitsounds().moments();
    assert_eq!((moments[0].volume(), moments[1].volume()), (70, 91));
    assert!(moments[0].hits().eq(moments[1].hits()), "same file, separate playback levels");
    let mut app = opened();
    let hits = app.document().unwrap().composer.hitsounds();
    let layers: Vec<_> = hits.moments().iter().flat_map(|m| m.hits().map(|lane| (m.time().ms(), m.hit_volume(lane)))).collect();
    assert_eq!(layers, [(1000.0, 70), (1000.2, 40), (2000.0, 70), (2000.2, 40)]);
    let both = fs::read(&map).unwrap();
    save(&mut app);
    assert_eq!(fs::read(&map).unwrap(), both);

    // An actual edit to the restored group must use the current rendering rule.
    let kick = SampleIdentity::File("kick.wav".into());
    let moment = app.document().unwrap().composer.hitsounds().moments().iter().position(|m| m.time().ms() == 1000.2).unwrap();
    app.select_hit(HitKey { moment, lane: kick }, false);
    app.set_selected_hits_volume(60);
    save(&mut app);
    let disk = Document::read(&map).unwrap();
    let moments = disk.composer.hitsounds().moments();
    assert_eq!((moments[0].volume(), moments[1].volume()), (100, 91));
    assert!(!moments[0].hits().eq(moments[1].hits()));
}

/// A hit sample volume over 100 in the `.osu` (osu! reads it, dawsu! keeps it) on a mix that is
/// turned down: Save makes the mix and plays it at 100 instead of stopping.
#[test]
fn a_mix_at_a_volume_over_100_saves() {
    let scratch = Scratch::new("mix-volume-over-100");
    let path = scratch.path("a.osu");
    std::fs::write(&path, b"osu file format v14\n[General]\nMode:0\n[TimingPoints]\n0,500,4,1,0,70,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:150:\n").unwrap();
    std::fs::write(scratch.path("normal-hitnormal3.wav"), sound(0, 4800, 0.9)).unwrap();
    std::fs::write(scratch.path("soft-hitnormal3.wav"), sound(0, 4800, 0.9)).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("sessions"));
    open(&mut app, path);
    let volume = app.doc_session.document.as_ref().unwrap().composer.hitsounds().moments()[0].volume();
    let layers = [(hitnormal(SampleSet::Normal), volume), (hitnormal(SampleSet::Soft), volume)];
    app.doc_session
        .document
        .as_mut()
        .unwrap()
        .composer
        .apply("Hits", |hits| hits.set_moment_state(dawsu_hitsounding::MomentId(0), volume, layers.iter().cloned()));
    app.save_with_backups(scratch.path("backups"));
    wait_save(&mut app);
}

/// A Save that wrote the 44-byte blank reopens without a decode warning for it, and a second
/// Save keeps the blank and the `.osu` as they are.
#[test]
fn a_saved_blank_reopens_and_resaves_unchanged() {
    let scratch = Scratch::new("mix-blank-round-trip");
    let silence = || encode_wav16(&[0.0; 9600]).unwrap();
    save_two_hitnormals(&scratch, silence(), silence());
    let saved = std::fs::read(scratch.path("a.osu")).unwrap();
    let files = dawsu_osu_format::list_folder(&scratch.path("")).unwrap();
    let blank = files.iter().find(|name| name.contains("hitnormal2")).expect("the blank mix").clone();
    assert_eq!(std::fs::read(scratch.path(&blank)).unwrap(), STANDARD_SILENT_WAV);

    let mut reopened = Application::headless();
    reopened.doc_session.project_root = Some(scratch.path("sessions"));
    open(&mut reopened, scratch.path("a.osu"));
    assert!(!reopened.shell.warnings.iter().any(|w| w.contains(blank.as_str())), "{:?}", reopened.shell.warnings);
    reopened.save_with_backups(scratch.path("backups"));
    wait_save(&mut reopened);
    assert_eq!(std::fs::read(scratch.path("a.osu")).unwrap(), saved);
    assert_eq!(dawsu_osu_format::list_folder(&scratch.path("")).unwrap(), files);
}

/// A Generate that makes no indexed mix sends no index schema, so it never clears the mapset's
/// (the schema keeps custom indexes stable for every difficulty's Export).
#[test]
fn a_generate_without_indexed_mixes_keeps_the_index_schema() {
    let scratch = Scratch::new("mix-generate-keeps-schema");
    let map = scratch.path("Artist - Song (Mapper) [Hard].osu");
    let header = "osu file format v14\n[General]\nMode:0\n[Metadata]\nVersion:Hard\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n";
    std::fs::write(scratch.path("a.wav"), sound(0, 4800, 0.3)).unwrap();
    std::fs::write(scratch.path("b.wav"), sound(0, 4800, 0.3)).unwrap();
    // No mix at all, then a file-name mix only (no custom index).
    for objects in ["256,192,1000,1,0,0:0:0:50:a.wav\n", "256,192,1000,1,0,0:0:0:50:a.wav\n300,192,1000,1,0,0:0:0:50:b.wav\n"] {
        std::fs::write(&map, format!("{header}{objects}")).unwrap();
        let doc = Document::read(&map).unwrap();
        let mut source = crate::output::Source::from_document(&doc);
        source.export_index_schema = [("kept".to_string(), 7)].into();
        let plan = crate::output::generate(&source, &|| false).unwrap();
        assert!(plan.export_index_schema.as_ref().is_none_or(|schema| schema.contains_key("kept")), "{:?}", plan.export_index_schema);
    }
}

/// Q2/Q10: a mix whose loudest part is still late after its own silence is trimmed is written,
/// with one warning at the hit that plays it.
#[test]
fn a_save_warns_about_a_late_mix_and_still_writes_it() {
    let scratch = Scratch::new("mix-late-impact-save");
    let app = save_two_hitnormals(&scratch, sound(576, 4800, 0.6), sound(576, 4800, 0.2));
    assert!(!app.is_dirty(), "the Save went through");
    let written = std::fs::read(scratch.path("a.osu")).unwrap();
    assert!(String::from_utf8_lossy(&written).contains(":2:"), "the circle plays the mix at index 2");
    let problems = app.output_problems();
    assert_eq!(problems.len(), 1, "{:?}", problems.iter().map(|p| &p.message).collect::<Vec<_>>());
    assert!(problems[0].message.contains("later than the 5 ms"), "{}", problems[0].message);
    assert_eq!(problems[0].time, 1000.0);
}

/// A role whose sounds are all silent is the official 44-byte blank, and a clipping mix is
/// written under -0.3 dBTP with the volume made up.
#[test]
fn a_save_writes_the_blank_for_silence_and_never_clips() {
    let silent = Scratch::new("mix-silent-save");
    save_two_hitnormals(&silent, encode_wav16(&[0.0; 9600]).unwrap(), STANDARD_SILENT_WAV.to_vec());
    let mixes: Vec<_> = dawsu_osu_format::list_folder(&silent.path("")).unwrap().into_iter().filter(|name| name.contains("hitnormal2")).collect();
    assert_eq!(mixes.len(), 1, "{mixes:?}");
    assert_eq!(std::fs::read(silent.path(&mixes[0])).unwrap(), STANDARD_SILENT_WAV);

    let loud = Scratch::new("mix-loud-save");
    let app = save_two_hitnormals(&loud, sound(0, 4800, 0.8), sound(0, 4800, 0.8));
    let mixes: Vec<_> = dawsu_osu_format::list_folder(&loud.path("")).unwrap().into_iter().filter(|name| name.contains("hitnormal2")).collect();
    let clip = dawsu_audio::decode(&loud.path(&mixes[0])).unwrap();
    let peak = dawsu_export::rc_master::true_peak(&clip.samples);
    assert!(peak <= dawsu_export::rc_master::WAV_CEILING + 1.0e-3, "true peak {peak}");
    let saved = Document::read(&loud.path("a.osu")).unwrap();
    assert_eq!(saved.composer.hitsounds().moments()[0].volume(), 100, "70 / s is over 100, so the volume caps");
    assert!(app.output_problems().iter().any(|p| p.message.contains("turned down")), "the capped volume is noted");
}

#[test]
fn rc_audit_forecasts_the_serialized_mix_without_writing() {
    let scratch = Scratch::new("rc-mix");
    let path = scratch.path("a.osu");
    std::fs::write(&path, MAP).unwrap();
    for name in ["normal-hitnormal3.wav", "soft-hitnormal3.wav"] {
        std::fs::write(scratch.path(name), sound(0, 4800, 0.98)).unwrap();
    }
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("sessions"));
    open(&mut app, path.clone());
    let layers = [(hitnormal(SampleSet::Normal), 10), (hitnormal(SampleSet::Soft), 9)];
    app.doc_session.document.as_mut().unwrap().composer.apply("Hits", |h| h.set_moment_state(dawsu_hitsounding::MomentId(0), 10, layers.iter().cloned()));
    let mut checks = crate::rc_audit::Checks::default();
    let deadline = Instant::now() + Duration::from_secs(60);
    let report = loop {
        if let Some(report) = checks.poll(&app) {
            break report;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(std::fs::read(&path).unwrap(), MAP);
    assert!(!report.findings.iter().any(|f| f.message.contains("estimates")), "{report:?}");
    let concurrent = std::env::var("T11_MV_ADDR").ok().map(|addr| {
        let folder = path.parent().unwrap().to_owned();
        std::thread::spawn(move || dawsu_mv_client::verify(&folder, addr.parse().unwrap()))
    });
    app.save_with_backups(scratch.path("backups"));
    wait_save(&mut app);
    let doc = Document::read(&path).unwrap();
    if let Some(worker) = concurrent {
        assert!(matches!(worker.join().unwrap(), dawsu_mv_client::Outcome::Ready(_)));
    }
    let volume = doc.composer.hitsounds().moments()[0].volume();
    println!("serialized mix {volume}% {report:?}");
    assert!(volume > 10);
    let predicted = report.findings.iter().find(|f| f.time == Some(1000.)).map(|f| f.level);
    assert_eq!(predicted, (volume <= 20).then_some(crate::rc_audit::Level::Minor));
    if let Ok(addr) = std::env::var("T11_MV_ADDR") {
        let dawsu_mv_client::Outcome::Ready(result) = dawsu_mv_client::verify(path.parent().unwrap(), addr.parse().unwrap()) else { panic!("MV unavailable") };
        let levels: Vec<_> =
            result.rows.iter().filter(|r| r.time_ms == Some(1000) && r.message.contains(&format!("{volume}%"))).map(|r| r.level.as_str()).collect();
        println!("MV volume levels {levels:?}");
        if volume <= 20 { assert!(levels.contains(&"Minor")) } else { assert!(levels.is_empty()) }
    }
}
