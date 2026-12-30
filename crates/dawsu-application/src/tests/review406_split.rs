use super::*;
use crate::working_copies::{Query, scan_in};
use dawsu_foundation::{SongTime, digest::sha256_hex};
use dawsu_hitsounding::choke::{Rule, Rules};
use std::fs;

fn fresh(root: &Path) -> Application {
    let mut app = Application::headless_with_projects(root.join("data"));
    app.shell.preferences.default_samples = root.join("skin");
    app.shell.preferences.hitsound_library = Some(root.join("library"));
    open(&mut app, root.join("map/a.osu"));
    app
}

fn fixture(root: &Path) -> Application {
    fs::create_dir(root.join("map")).unwrap();
    fs::create_dir(root.join("skin")).unwrap();
    fs::write(root.join("map/a.osu"), include_bytes!("../../tests/project-fixture.osu")).unwrap();
    fs::write(root.join("map/a.wav"), dawsu_test_support::wav16(48_000, 1, &vec![8192; 38400])).unwrap();
    fs::write(root.join("map/b.wav"), wave(4096)).unwrap();
    fs::write(root.join("map/pedal.wav"), wave(1024)).unwrap();
    fs::write(root.join("skin/normal-hitnormal.wav"), wave(2048)).unwrap();
    let mut app = fresh(root);
    app.set_hs_mode(true);
    app
}

fn draw(app: &mut Application, second: SampleIdentity) {
    app.doc_session.document.as_mut().unwrap().composer.apply("Loose hits", |hits| {
        for (ms, lane, level) in
            [(10000., SampleIdentity::File("a.wav".into()), 80), (10000.25, second.clone(), 40), (10250., SampleIdentity::File("pedal.wav".into()), 70)]
        {
            let id = hits.add_moment(SongTime::from_ms(ms), level);
            hits.add_hit_with_volume(id, lane, level);
        }
    });
}

// Follow the actual osu! circle, ignoring recovery and any obsolete WAVs still beside it.
fn saved_mix(root: &Path) -> (PathBuf, f32) {
    let doc = Document::read(&root.join("map/a.osu")).unwrap();
    let hits = doc.composer.hitsounds();
    let mut circles = hits.moments().iter().filter(|m| m.time().ms() == 10000.);
    let circle = circles.next().unwrap();
    assert!(circles.next().is_none());
    assert_eq!(circle.hits().count(), 1);
    let lane = circle.hits().next().unwrap();
    let SampleIdentity::File(name) = hits.lane(lane).unwrap().plays_as() else { panic!("no mix") };
    assert_ne!(name, "a.wav");
    (root.join("map").join(name), dawsu_hitsounding::listen::gain(lane, circle.hit_volume(lane)) as f32)
}

fn check_mix(root: &Path, frames: usize) {
    let (path, gain) = saved_mix(root);
    let clip = dawsu_audio::decode(&path).unwrap();
    assert_eq!(clip.sample_rate, 48000);
    assert_eq!(clip.samples.len() / clip.channels, frames, "{}", path.display());
    let level = |frame: usize| clip.samples[frame * clip.channels] * gain;
    assert!((level(4800) - 0.2).abs() < 0.0001);
    assert!((level(100) - level(4800)).abs() > 0.001, "missing skin hit");
    if frames == 12000 {
        assert!(level(frames - 1).abs() < 0.0001);
    } else {
        assert!((level(30000) - 0.2).abs() < 0.0001);
    }
}

#[test]
fn review406_clear_split_cut_after_restart_restores_full_mix() {
    let scratch = Scratch::new("review406-cut");
    let root = scratch.dir();
    let mut app = fixture(root);
    let normal = skin(SampleSet::Normal, Hitsound::Normal);
    draw(&mut app, normal.clone());
    let digest = sha256_hex(&fs::read(root.join("map/a.wav")).unwrap());
    let triggers = [SampleIdentity::File("pedal.wav".into())].into();
    let rules = Rules::from([("a.wav".into(), Rule { digest: digest.clone(), triggers })]);
    assert!(app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(rules.clone()));
    save_through_summary(&mut app, root.join("backups"));
    check_mix(root, 12000);
    drop(app);
    let check = |app: &Application, expected: &Rules| {
        let doc = app.document().unwrap();
        assert!(doc.project_save_block.is_none(), "{:?}", doc.project_save_block);
        let hits = doc.composer.hitsounds();
        assert_eq!(hits.choke_rules(), expected);
        for (time, lane, volume) in [(10000., SampleIdentity::File("a.wav".into()), 80), (10000.25, normal.clone(), 40)] {
            let hit = hits.moments().iter().find(|m| m.time().ms() == time && m.has_hit(&lane)).unwrap();
            assert_eq!(hit.hit_volume(&lane), volume);
        }
    };
    let mut app = fresh(root);
    check(&app, &rules);
    assert!(app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(Rules::new()));
    app.command("undo");
    check(&app, &rules);
    app.command("redo");
    check(&app, &Rules::new());
    save_through_summary(&mut app, root.join("backups"));
    check_mix(root, 38400);
    drop(app);
    check(&fresh(root), &Rules::new());
    assert_eq!(sha256_hex(&fs::read(root.join("map/a.wav")).unwrap()), digest);
}

#[test]
fn review406_find_split_source_and_jump() {
    for (second, first_ms) in [("a.wav", 10000.), ("b.wav", 10000.25)] {
        let scratch = Scratch::new("review406-uses");
        let root = scratch.dir();
        let mut app = fixture(root);
        draw(&mut app, SampleIdentity::File(second.into()));
        save_through_summary(&mut app, root.join("backups"));
        drop(app);
        let (mix, _) = saved_mix(root);
        assert!(dawsu_audio::decode(&mix).unwrap().samples.iter().any(|s| *s != 0.));
        let query = Query::Sound(root.join("map").join(second));
        let scan = || scan_in(&[root.join("map/a.osu")], &query, Some(&root.join("data")), &|| false).unwrap();
        let found = scan();
        assert_eq!(found.confirmed, 1, "{found:?}");
        let row = &found.rows[0];
        assert_eq!(row.first_use, Some(("Layer in mix".into(), second.into())));
        assert_eq!(row.first_ms, Some(first_ms));
        assert!(!row.details.contains("Unused here"));
        let mut app = fresh(root);
        assert!(row.is_loaded(&app) && !app.is_dirty());
        app.seek_timeline(row.first_ms.unwrap());
        assert_eq!(app.position_ms(), first_ms);
        let lane = SampleIdentity::File(second.into());
        assert!(app.document().unwrap().composer.hitsounds().moments().iter().any(|m| m.time().ms() == app.position_ms() && m.has_hit(&lane)));
        drop(app);
        let source = root.join("map").join(second);
        let original = fs::read(&source).unwrap();
        fs::write(&source, wave(512)).unwrap();
        assert_eq!(scan().confirmed, 0, "same name, different source bytes");
        fs::write(source, original).unwrap();
        fs::write(mix, wave(3072)).unwrap();
        let changed = scan();
        assert_eq!(changed.confirmed, 0, "{changed:?}");
        assert_eq!(changed.rows[0].first_ms, None);
        assert!(changed.rows[0].details.contains("Unverified layer"));
    }
}

#[test]
fn review406_missing_mix_preserves_direct_use_only() {
    let scratch = Scratch::new("review406-missing-mix");
    let root = scratch.dir();
    let mut app = fixture(root);
    app.doc_session.document.as_mut().unwrap().composer.apply("Mix and direct use", |hits| {
        let mix = hits.add_moment(SongTime::from_ms(10000.), 80);
        hits.add_hit_with_volume(mix, SampleIdentity::File("a.wav".into()), 80);
        hits.add_hit_with_volume(mix, SampleIdentity::File("b.wav".into()), 40);
        let direct = hits.add_moment(SongTime::from_ms(12000.), 80);
        hits.add_hit_with_volume(direct, SampleIdentity::File("a.wav".into()), 80);
    });
    save_through_summary(&mut app, root.join("backups"));
    drop(app);
    let scan = |name: &str| {
        let query = Query::Sound(root.join("map").join(name));
        scan_in(&[root.join("map/a.osu")], &query, Some(&root.join("data")), &|| false).unwrap()
    };
    let before = scan("a.wav");
    assert_eq!(before.rows[0].first_ms, Some(10000.), "{before:?}");
    assert!(before.rows[0].details.contains("Layer in mix · a.wav"));
    assert!(before.rows[0].details.contains("Direct · a.wav"));
    let (mix, _) = saved_mix(root);
    fs::rename(mix, root.join("outside-map.wav")).unwrap();
    let direct = scan("a.wav");
    assert!(direct.skipped.is_empty(), "{direct:?}");
    assert_eq!(direct.confirmed, 1, "{direct:?}");
    let row = &direct.rows[0];
    assert_eq!(row.first_use, Some(("Direct".into(), "a.wav".into())));
    assert_eq!(row.first_ms, Some(12000.));
    assert!(row.details.contains("Unverified layer · a.wav"));
    assert!(!row.details.contains("Layer in mix"));
    let only_layer = scan("b.wav");
    assert!(only_layer.skipped.is_empty(), "{only_layer:?}");
    assert_eq!(only_layer.confirmed, 0);
    let row = &only_layer.rows[0];
    assert_eq!(row.first_ms, None);
    assert_eq!(row.first_use, None);
    assert!(row.details.contains("Unverified layer · b.wav"));
    assert!(!row.details.contains("Layer in mix"));
}

#[cfg(windows)]
#[test]
fn review406_locked_mix_preserves_direct_use_only() {
    use std::os::windows::fs::OpenOptionsExt;

    let scratch = Scratch::new("review406-locked-mix");
    let root = scratch.dir();
    let mut app = fixture(root);
    app.doc_session.document.as_mut().unwrap().composer.apply("Mix and direct use", |hits| {
        let mix = hits.add_moment(SongTime::from_ms(10000.), 80);
        hits.add_hit_with_volume(mix, SampleIdentity::File("a.wav".into()), 80);
        hits.add_hit_with_volume(mix, SampleIdentity::File("b.wav".into()), 40);
        let direct = hits.add_moment(SongTime::from_ms(12000.), 80);
        hits.add_hit_with_volume(direct, SampleIdentity::File("a.wav".into()), 80);
    });
    save_through_summary(&mut app, root.join("backups"));
    drop(app);
    let (mix, _) = saved_mix(root);
    let source = root.join("map/a.wav");
    let query = Query::Sound(source.clone());
    let scan = || scan_in(&[root.join("map/a.osu")], &query, Some(&root.join("data")), &|| false).unwrap();
    let before = scan();
    assert_eq!(before.rows[0].first_ms, Some(10000.), "{before:?}");
    assert!(before.rows[0].details.contains("Layer in mix · a.wav"));
    assert!(before.rows[0].details.contains("Direct · a.wav"));

    // Different sizes skip the candidate byte comparison. Only layer verification needs the mix bytes.
    let lock = fs::File::options().read(true).share_mode(0).open(&mix).unwrap();
    assert_ne!(fs::metadata(&mix).unwrap().len(), fs::metadata(source).unwrap().len());
    assert_eq!(fs::File::open(&mix).unwrap_err().raw_os_error(), Some(32)); // ERROR_SHARING_VIOLATION
    let found = scan();
    drop(lock);
    assert!(found.skipped.is_empty(), "{found:?}");
    assert_eq!(found.confirmed, 1, "{found:?}");
    let row = &found.rows[0];
    assert_eq!(row.first_use, Some(("Direct".into(), "a.wav".into())));
    assert_eq!(row.first_ms, Some(12000.));
    assert!(row.details.contains("Unverified layer · a.wav"));
    assert!(!row.details.contains("Layer in mix"));
}

#[test]
fn review406_moving_trigger_past_end_restores_split_mix() {
    let scratch = Scratch::new("review406-moved-cut");
    let root = scratch.dir();
    let mut app = fixture(root);
    draw(&mut app, skin(SampleSet::Normal, Hitsound::Normal));
    let pedal = SampleIdentity::File("pedal.wav".into());
    let digest = sha256_hex(&fs::read(root.join("map/a.wav")).unwrap());
    let rules = Rules::from([("a.wav".into(), Rule { digest, triggers: [pedal.clone()].into() })]);
    assert!(app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(rules.clone()));
    save_through_summary(&mut app, root.join("backups"));
    check_mix(root, 12000);
    drop(app);
    let mut app = fresh(root);
    app.doc_session.document.as_mut().unwrap().composer.apply("Move pedal beyond sample end", |hits| {
        let i = hits.moments().iter().position(|m| m.time().ms() == 10250. && m.has_hit(&pedal)).unwrap();
        hits.remove_hit(dawsu_hitsounding::MomentId(i), &pedal);
        let later = hits.add_moment(SongTime::from_ms(11000.), 70);
        hits.add_hit_with_volume(later, pedal.clone(), 70);
    });
    save_through_summary(&mut app, root.join("backups"));
    check_mix(root, 38400);
    drop(app);
    let app = fresh(root);
    let hits = app.document().unwrap().composer.hitsounds();
    assert_eq!(hits.choke_rules(), &rules);
    assert!(hits.moments().iter().any(|m| m.time().ms() == 11000. && m.has_hit(&pedal)));
}

#[cfg(windows)]
#[test]
fn review406_locked_same_size_candidate_preserves_direct_use() {
    use std::os::windows::fs::OpenOptionsExt;

    let scratch = Scratch::new("review406-locked-candidate");
    let root = scratch.dir();
    let mut app = fixture(root);
    app.doc_session.document.as_mut().unwrap().composer.apply("Direct use", |hits| {
        let direct = hits.add_moment(SongTime::from_ms(12000.), 80);
        hits.add_hit_with_volume(direct, SampleIdentity::File("a.wav".into()), 80);
    });
    save_through_summary(&mut app, root.join("backups"));
    drop(app);
    let source = root.join("map/a.wav");
    let copy = root.join("map/other.wav");
    fs::copy(&source, &copy).unwrap();
    let lock = fs::File::options().read(true).share_mode(0).open(&copy).unwrap();
    assert_eq!(fs::File::open(&copy).unwrap_err().raw_os_error(), Some(32));
    let found = scan_in(&[root.join("map/a.osu")], &Query::Sound(source), Some(&root.join("data")), &|| false).unwrap();
    drop(lock);
    assert!(found.skipped.is_empty(), "{:?}", found.skipped);
    assert_eq!(found.confirmed, 1);
    assert_eq!(found.rows[0].first_ms, Some(12000.));
    assert_eq!(found.rows[0].first_use, Some(("Direct".into(), "a.wav".into())));
}

#[test]
fn review406_named_split_keeps_restored_gain_on_next_save() {
    let scratch = Scratch::new("review406-named-restored");
    let root = scratch.dir();
    let mut app = fixture(root);
    draw(&mut app, SampleIdentity::File("b.wav".into()));
    let digest = sha256_hex(&fs::read(root.join("map/a.wav")).unwrap());
    let triggers = [SampleIdentity::File("pedal.wav".into())].into();
    let rules = Rules::from([("a.wav".into(), Rule { digest, triggers })]);
    assert!(app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(rules));
    let verify = |frames| {
        let (path, gain) = saved_mix(root);
        let clip = dawsu_audio::decode(&path).unwrap();
        assert_eq!(clip.samples.len() / clip.channels, frames);
        // Both named sources play at full role gain, even through a numbered hitnormal.
        let level = |i: usize| clip.samples[i * clip.channels] * gain;
        assert!((level(100) - 0.25).abs() < 0.0001);
        assert!((level(4800) - 0.20).abs() < 0.0001);
    };
    save_through_summary(&mut app, root.join("backups"));
    verify(12000);
    drop(app);
    let mut app = fresh(root);
    assert!(app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(Rules::new()));
    save_through_summary(&mut app, root.join("backups"));
    verify(38400);
    drop(app);
    let mut app = fresh(root);
    app.doc_session.document.as_mut().unwrap().composer.apply("Unrelated hit", |hits| {
        let id = hits.add_moment(SongTime::from_ms(12000.), 70);
        hits.add_hit(id, SampleIdentity::File("pedal.wav".into()));
    });
    save_through_summary(&mut app, root.join("backups"));
    verify(38400);
}

fn compare_late_split(second: SampleIdentity, restart: bool) {
    let run = |late: bool| {
        let scratch = Scratch::new("review406-r3-late");
        let root = scratch.dir();
        let mut app = fixture(root);
        let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
        let pedal = SampleIdentity::File("pedal.wav".into());
        composer.apply("Natural split", |hits| {
            for (ms, lane, level) in [(10000., SampleIdentity::File("a.wav".into()), 80), (10000.25, second.clone(), 40), (11000., pedal.clone(), 70)] {
                let id = hits.add_moment(SongTime::from_ms(ms), level);
                hits.add_hit_with_volume(id, lane, level);
            }
        });
        if late {
            let digest = sha256_hex(&fs::read(root.join("map/a.wav")).unwrap());
            assert!(composer.set_choke_rules(Rules::from([("a.wav".into(), Rule { digest, triggers: [pedal].into() })])));
        }
        let snapshot = || {
            let (path, gain) = saved_mix(root);
            let clip = dawsu_audio::decode(&path).unwrap();
            assert_eq!(clip.samples.len() / clip.channels, 38400);
            let level = clip.samples[4800 * clip.channels] * gain;
            assert!(level > 0.);
            (level, gain, path.file_name().unwrap().to_owned(), sha256_hex(&fs::read(path).unwrap()))
        };
        save_through_summary(&mut app, root.join("backups"));
        let first = snapshot();
        if restart {
            drop(app);
            app = fresh(root);
        }
        assert_eq!(app.document().unwrap().composer.hitsounds().choke_rules().len(), usize::from(late));
        app.doc_session.document.as_mut().unwrap().composer.apply("Unrelated hit", |hits| {
            let id = hits.add_moment(SongTime::from_ms(12000.), 70);
            hits.add_hit(id, SampleIdentity::File("pedal.wav".into()));
        });
        save_through_summary(&mut app, root.join("backups"));
        assert_eq!(snapshot(), first, "after edit, late={late}, restart={restart}");
        first
    };
    assert_eq!(run(false), run(true));
}

#[test]
fn review406_r3_late_named_split() {
    compare_late_split(SampleIdentity::File("b.wav".into()), false);
}

#[test]
fn review406_r3_late_skin_split_after_restart() {
    compare_late_split(skin(SampleSet::Normal, Hitsound::Normal), true);
}

#[cfg(windows)]
#[test]
fn review406_r3_unreadable_renamed_candidate() {
    use std::{cell::Cell, os::windows::fs::OpenOptionsExt};

    let scratch = Scratch::new("review406-r3-locked");
    let root = scratch.dir();
    let map = root.join("map");
    fs::create_dir(&map).unwrap();
    let source = root.join("a.wav");
    let other = map.join("other.wav");
    fs::write(&source, wave(8192)).unwrap();
    fs::copy(&source, &other).unwrap();
    let file = map.join("test.osu");
    let text = include_str!("../../tests/project-fixture.osu").replace("1000,1,8,0:0:0:0:", "1000,1,0,0:0:0:80:other.wav");
    fs::write(&file, &text).unwrap();
    let query = Query::Sound(source.clone());
    let scan = |cancel: &dyn Fn() -> bool| scan_in(std::slice::from_ref(&file), &query, None, cancel);
    let lock = fs::File::options().read(true).share_mode(0).open(&other).unwrap();
    assert_eq!(fs::File::open(&other).unwrap_err().raw_os_error(), Some(32));
    let calls = Cell::new(0);
    let found = scan(&|| {
        calls.set(calls.get() + 1);
        false
    })
    .unwrap();
    let halfway = calls.get() / 2;
    calls.set(0);
    assert_eq!(
        scan(&|| {
            calls.set(calls.get() + 1);
            calls.get() > halfway
        })
        .unwrap_err(),
        "Search cancelled"
    );
    assert_eq!((found.confirmed, found.exact, found.rows.len()), (0, 0, 1), "{found:?}");
    let row = &found.rows[0];
    assert!(row.details.starts_with("Unverified") && row.details.contains("other.wav"), "{row:?}");
    assert!(row.first_ms.is_none() && row.first_use.is_none() && !row.exact_file);

    fs::copy(source, map.join("direct.wav")).unwrap();
    fs::write(&file, format!("{text}\n256,192,2000,1,0,0:0:0:80:direct.wav\n")).unwrap();
    let both = scan(&|| false).unwrap();
    assert_eq!(both.confirmed, 1, "{both:?}");
    let row = &both.rows[0];
    assert_eq!(row.first_ms, Some(2000.));
    assert_eq!(row.first_use, Some(("Direct".into(), "direct.wav".into())));
    assert!(row.details.lines().any(|line| line.starts_with("Unverified") && line.contains("other.wav")));
    drop(lock);
    assert_eq!(scan(&|| false).unwrap().rows[0].first_ms, Some(1000.));
}

#[test]
fn review406_low_indexed_split_keeps_restored_mix_after_restart() {
    let scratch = Scratch::new("review406-indexed-restored");
    let root = scratch.dir();
    drop(fixture(root));
    let source = root.join("map/soft-hitnormal2.wav");
    fs::copy(root.join("map/a.wav"), &source).unwrap();
    fs::copy(root.join("map/b.wav"), root.join("map/soft-hitnormal3.wav")).unwrap();
    let mut app = fresh(root);
    app.set_hs_mode(true);
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    let pedal = SampleIdentity::File("pedal.wav".into());
    composer.apply("Indexed split", |hits| {
        for (ms, index, level) in [(10000., 2, 80), (10000.25, 3, 40)] {
            let id = hits.add_moment(SongTime::from_ms(ms), level);
            hits.add_hit_with_volume(id, standard(SampleSet::Soft, Hitsound::Normal, index), level);
        }
        let id = hits.add_moment(SongTime::from_ms(10250.), 70);
        hits.add_hit(id, pedal.clone());
    });
    let digest = sha256_hex(&fs::read(source).unwrap());
    assert!(composer.set_choke_rules(Rules::from([("soft-hitnormal2.wav".into(), Rule { digest, triggers: [pedal].into() })])));
    let snapshot = |frames| {
        let (path, gain) = saved_mix(root);
        let clip = dawsu_audio::decode(&path).unwrap();
        assert_eq!(clip.samples.len() / clip.channels, frames);
        (gain, sha256_hex(&fs::read(&path).unwrap()), path)
    };
    save_through_summary(&mut app, root.join("backups"));
    snapshot(12000);
    drop(app);
    let mut app = fresh(root);
    assert!(app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(Rules::new()));
    save_through_summary(&mut app, root.join("backups"));
    let restored = snapshot(38400);
    drop(app);
    let mut app = fresh(root);
    app.doc_session.document.as_mut().unwrap().composer.apply("Unrelated hit", |hits| {
        let id = hits.add_moment(SongTime::from_ms(15000.), 70);
        hits.add_hit(id, SampleIdentity::File("pedal.wav".into()));
    });
    save_through_summary(&mut app, root.join("backups"));
    assert_eq!(snapshot(38400), restored);
}
