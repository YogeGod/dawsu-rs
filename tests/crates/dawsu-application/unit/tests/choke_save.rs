use super::*;
use dawsu_foundation::digest::sha256_hex;
use dawsu_hitsounding::choke::{Rule, Rules};
use std::fs;

fn setup(scratch: &Scratch, source: &str, sample: &str) -> (Application, PathBuf, Rules) {
    setup_in(scratch, scratch.dir(), source, sample)
}

fn setup_in(scratch: &Scratch, folder: &std::path::Path, source: &str, sample: &str) -> (Application, PathBuf, Rules) {
    let bytes = dawsu_test_support::wav16(48_000, 1, &[8192; 4800]);
    fs::write(folder.join(source), &bytes).unwrap();
    fs::write(folder.join("pedal.wav"), wave(1000)).unwrap();
    let map = sample_osu("Hats", &[&format!("256,192,1000,1,0,{sample}"), "256,192,1040,1,0,0:0:0:85:pedal.wav", "256,192,1200,1,0,0:0:0:85:"]);
    let path = folder.join("hats.osu");
    fs::write(&path, map).unwrap();
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open(&mut app, path.clone());
    let triggers = [SampleIdentity::File("pedal.wav".into())].into();
    let rules = Rules::from([(source.to_owned(), Rule { digest: sha256_hex(&bytes), triggers })]);
    assert!(app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(rules.clone()));
    (app, path, rules)
}

#[test]
fn choke_save_cold_reopen_and_clear() {
    for (name, sample, lane) in [
        ("open.wav", "0:0:0:65:open.wav", SampleIdentity::File("open.wav".into())),
        ("normal-hitnormal2.wav", "1:0:2:65:", standard(SampleSet::Normal, Hitsound::Normal, 2)),
    ] {
        let scratch = Scratch::new("choke-save");
        let folder = scratch.path("mapset");
        fs::create_dir(&folder).unwrap();
        let (mut app, path, rules) = setup_in(&scratch, &folder, name, sample);
        let visible = |app: &Application| {
            let scene = crate::view::snapshot_scene(app, true).unwrap();
            scene.lane_order.iter().map(|&row| scene.lanes[row].colour_key.clone()).collect::<std::collections::BTreeSet<_>>()
        };
        let before = visible(&app);
        let source = fs::read(folder.join(name)).unwrap();
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(visible(&app), before);
        let baked = fs::read(&path).unwrap();
        let disk = Document::read(&path).unwrap();
        let hits = disk.composer.hitsounds();
        let first = &hits.moments()[0];
        let variant = first.hits().next().unwrap();
        assert_ne!(variant, &lane);
        assert_eq!(first.hit_volume(variant), 65);
        assert_eq!(dawsu_hitsounding::listen::gain(variant, 65), dawsu_hitsounding::listen::gain(&lane, 65));
        let SampleIdentity::File(file) = hits.lane(variant).unwrap().plays_as() else { panic!("no variant") };
        let clip = dawsu_audio::decode(&folder.join(&file)).unwrap();
        assert_eq!((clip.channels, clip.sample_rate, clip.samples.len()), (1, 48_000, 1920));
        assert_eq!(clip.samples[0], 0.25);
        assert_eq!(clip.samples[1919], 0.);
        assert!(hits.moments()[1].has_hit(&SampleIdentity::File("pedal.wav".into())));
        drop(app);
        let mut app = Application::headless_with_projects(scratch.path("data"));
        open(&mut app, path.clone());
        assert_eq!(visible(&app), before);
        let restored = app.document().unwrap().composer.hitsounds();
        assert!(restored.is_lane_hidden(variant));
        assert_eq!(restored.moments()[0].hits().collect::<Vec<_>>(), [&lane]);
        assert!(restored.moments()[0].has_hit(&lane));
        assert_eq!(restored.choke_rules(), &rules);
        save_through_summary(&mut app, scratch.path("backups"));
        assert_eq!(fs::read(&path).unwrap(), baked);
        assert!(app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(Rules::new()));
        save_through_summary(&mut app, scratch.path("backups"));
        assert!(Document::read(&path).unwrap().composer.hitsounds().moments()[0].has_hit(&lane));
        assert_eq!(fs::read(folder.join(name)).unwrap(), source);
    }
}

#[test]
fn choke_save_checks_cancel_and_changed_source() {
    let scratch = Scratch::new("choke-changed");
    let (app, path, _) = setup(&scratch, "open.wav", "0:0:0:65:open.wav");
    let doc = app.document().unwrap();
    let prepare = |cancel: bool| crate::choke_bake::prepare(doc.composer.hitsounds(), &doc.pending, path.parent().unwrap(), &|| cancel);
    assert!(prepare(true).is_err());
    fs::write(scratch.path("open.wav"), wave(36)).unwrap();
    assert!(prepare(false).is_err());
    assert!(doc.pending.checked_claimed_names().unwrap().is_empty());
}

#[test]
fn choke_save_layered_snare_keeps_level_and_tail() {
    let scratch = Scratch::new("choke-layered");
    fs::write(scratch.path("snare.wav"), dawsu_test_support::wav16(48_000, 1, &[4096; 4800])).unwrap();
    let (mut app, path, _) = setup(&scratch, "open.wav", "0:0:0:65:open.wav");
    let snare = SampleIdentity::File("snare.wav".into());
    app.doc_session.document.as_mut().unwrap().composer.apply("Add snare", |h| h.add_hit_with_volume(dawsu_hitsounding::MomentId(0), snare.clone(), 40));
    save_through_summary(&mut app, scratch.path("backups"));
    let disk = Document::read(&path).unwrap();
    let hits = disk.composer.hitsounds();
    let first = &hits.moments()[0];
    let lane = first.hits().next().unwrap();
    let gain = dawsu_hitsounding::listen::gain(lane, first.hit_volume(lane)) as f32;
    let SampleIdentity::File(name) = hits.lane(lane).unwrap().plays_as() else { panic!("missing mix") };
    let mix = dawsu_audio::decode(&scratch.path(&name)).unwrap();
    assert!((mix.samples[0] * gain - (0.25 * 0.65 + 0.125 * 0.40)).abs() < 0.00001);
    assert!((mix.samples[2400 * mix.channels] * gain - 0.125 * 0.40).abs() < 0.00001);
    drop(app);
    let mut reopened = Application::headless_with_projects(scratch.path("data"));
    open(&mut reopened, path);
    let first = &reopened.document().unwrap().composer.hitsounds().moments()[0];
    assert!(first.has_hit(&snare) && first.has_hit(&SampleIdentity::File("open.wav".into())));
    assert_eq!(first.hit_volume(&snare), 40);
}

#[test]
fn choke_save_moving_pedal_after_reopen_restores_natural_length() {
    let scratch = Scratch::new("choke-pedal");
    let (mut app, path, _) = setup(&scratch, "open.wav", "0:0:0:65:open.wav");
    save_through_summary(&mut app, scratch.path("backups"));
    drop(app);
    let mut reopened = Application::headless_with_projects(scratch.path("data"));
    open(&mut reopened, path.clone());
    let pedal = SampleIdentity::File("pedal.wav".into());
    reopened.doc_session.document.as_mut().unwrap().composer.apply("Move pedal", |h| {
        h.set_moment_state(dawsu_hitsounding::MomentId(1), 85, [(skin(SampleSet::Normal, Hitsound::Normal), 85)]);
        let id = dawsu_hitsounding::MomentId(2);
        h.set_moment_state(id, 85, [(pedal.clone(), 85)]);
    });
    save_through_summary(&mut reopened, scratch.path("backups"));
    let disk = Document::read(&path).unwrap();
    let hits = disk.composer.hitsounds();
    assert!(hits.moments()[0].has_hit(&SampleIdentity::File("open.wav".into())));
    assert!(hits.moments()[2].has_hit(&pedal));
}

#[test]
fn choke_save_interruption_keeps_rules_with_the_matching_map() {
    if let Ok(point) = std::env::var("DAWSU_HAT_SAVE_POINT") {
        let root = PathBuf::from(std::env::var_os("DAWSU_HAT_SAVE_ROOT").unwrap());
        let mut app = Application::headless_with_projects(root.join("data"));
        open(&mut app, root.join("hats.osu"));
        let digest = sha256_hex(&fs::read(root.join("open.wav")).unwrap());
        let triggers = [SampleIdentity::File("pedal.wav".into())].into();
        let rules = Rules::from([("open.wav".into(), Rule { digest, triggers })]);
        app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(rules);
        super::STOP_SAVE_AT.set(point).unwrap();
        save_through_summary(&mut app, root.join("backups"));
        panic!("Save did not reach the interruption point");
    }
    for point in ["after-stage", "before-commit", "after-commit"] {
        let scratch = Scratch::new("choke-crash");
        let (app, path, rules) = setup(&scratch, "open.wav", "0:0:0:65:open.wav");
        drop(app);
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap(), "--nocapture"])
            .env("DAWSU_HAT_SAVE_POINT", point)
            .env("DAWSU_HAT_SAVE_ROOT", scratch.dir())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(73));
        let mut cold = Application::headless_with_projects(scratch.path("data"));
        open(&mut cold, path.clone());
        let hits = cold.document().unwrap().composer.hitsounds();
        assert!(hits.moments()[0].has_hit(&SampleIdentity::File("open.wav".into())), "{point}");
        let written = !fs::read_to_string(path).unwrap().contains(":open.wav");
        assert_eq!(written, point != "after-stage");
        assert_eq!(hits.choke_rules(), &if written { rules } else { Rules::new() }, "{point}");
    }
}

#[test]
fn choke_save_shares_equal_cuts_only_and_releases_cancelled_claims() {
    use dawsu_foundation::SongTime;
    let scratch = Scratch::new("choke-variants");
    let (app, path, _) = setup(&scratch, "open.wav", "0:0:0:65:open.wav");
    let doc = app.document().unwrap();
    let mut hits = doc.composer.hitsounds().clone();
    let open = SampleIdentity::File("open.wav".into());
    let pedal = SampleIdentity::File("pedal.wav".into());
    for (time, lane) in [(1500., &open), (1540., &pedal), (1535., &open), (1800., &open)] {
        let id = hits.add_moment(SongTime::from_ms(time), 32);
        hits.add_hit(id, lane.clone());
    }
    let prepare = |cancel: &dyn Fn() -> bool| crate::choke_bake::prepare(&hits, &doc.pending, path.parent().unwrap(), cancel);
    let cancel = || !doc.pending.checked_claimed_names().unwrap().is_empty();
    assert!(prepare(&cancel).is_err());
    assert!(doc.pending.checked_claimed_names().unwrap().is_empty());
    let baked = prepare(&|| false).unwrap().unwrap();
    assert_eq!(baked.pending.files().count(), 2);
    assert_eq!(baked.remaps[&(0, open.clone())], baked.remaps[&(3, open.clone())]);
    assert_ne!(baked.remaps[&(0, open.clone())], baked.remaps[&(5, open.clone())]);
    let SampleIdentity::File(short) = &baked.remaps[&(5, open.clone())] else { panic!() };
    let clip = dawsu_audio::decode(&baked.pending.get(short).unwrap().path).unwrap();
    assert_eq!(clip.samples.len(), 240);
    assert_eq!(clip.samples.last(), Some(&0.));
    assert!(baked.hits.moments()[6].has_hit(&open));
    assert!(hits.moments()[0].has_hit(&open));
    drop(baked);
    assert!(doc.pending.checked_claimed_names().unwrap().is_empty());
}
