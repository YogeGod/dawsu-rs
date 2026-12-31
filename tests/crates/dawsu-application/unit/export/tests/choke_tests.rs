use super::left_out_tests::{SKIN, Set, difficulty, set};
use super::*;
use dawsu_hitsounding::choke::{Rule, index};

const OPEN: &str = "soft-hitnormal3.wav";

fn check_target(path: &std::path::Path, name: &str) {
    let file = dawsu_osu_format::OsuFile::from_bytes(std::fs::read(path).unwrap());
    let names = crate::pending::listing(path.parent().unwrap(), &Default::default()).unwrap();
    let dawsu_hitsounding::Decompiled::Done(hits) = dawsu_hitsounding::decompile(&file, &names, &|| false, &mut |_, _| {}) else { panic!() };
    let moment = &hits.moments()[0];
    let lane = moment.hits().next().unwrap();
    assert_eq!(hits.lane(lane).unwrap().plays_as(), SampleIdentity::File(name.into()));
    assert_eq!(moment.hit_volume(lane), 70);
}

fn hat_mapset(name: &str) -> Set {
    let source = difficulty(0, "HS", SKIN, &["256,192,1000,1,0,2:0:3:70:", "256,192,1030,1,0,2:0:4:70:"]);
    let targets = ["Easy", "Hard", "Other"].map(|v| (v, difficulty(0, v, SKIN, &["100,100,1000,1,0,0:0:0:0:"])));
    set(name, &source, &targets, &[OPEN, "soft-hitnormal4.wav"])
}

fn hats(name: &str) -> Set {
    let mut set = hat_mapset(name);
    apply_hat_rule(&mut set);
    set
}

fn apply_hat_rule(set: &mut Set) {
    let digest = dawsu_foundation::digest::sha256_hex(&std::fs::read(set.scratch.path(OPEN)).unwrap());
    let composer = &mut set.app.doc_session.document.as_mut().unwrap().composer;
    let triggers = composer.hitsounds().moments()[1].hits().cloned().collect();
    composer.set_choke_rules([(OPEN.into(), Rule { digest, triggers })].into());
    assert_eq!(index(composer.hitsounds()).len(), 1);
}

#[test]
fn choke_direct_cycle_uses_source_trigger_outside_both_targets() {
    let mut set = hats("choke-direct-cycle");
    let other = set.text(2);
    let original = std::fs::read(set.scratch.path(OPEN)).unwrap();
    let range = (900.0, 1020.0);
    set.app.set_locators(range.0, range.1, false);
    let id = set.preview_with(ExportOptions {
        targets: set.targets[..2].to_vec(),
        copy: CopyOptions { range: Some(range), ..Default::default() },
        ..Default::default()
    });
    let authored = dawsu_hitsounding::rules::read_sample_file_name(OPEN).unwrap();
    for (_, reports) in set.plan().moments() {
        assert_eq!(reports[0].lanes, std::slice::from_ref(&authored));
    }
    let names = set.plan().pending_names();
    assert_eq!(names.len(), 1, "{names:?}");
    let name = &names[0];
    assert!(name.starts_with("soft-hitnormal"));
    assert_ne!(name, OPEN);
    set.write(id);
    for target in &set.targets[..2] {
        check_target(target, name);
    }
    let cut = dawsu_audio::decode(&set.scratch.path(name)).unwrap();
    assert_eq!((cut.channels, cut.sample_rate, cut.samples.len()), (2, 48000, 1440 * 2));
    assert!(cut.samples[0] > 0.1);
    assert_eq!(cut.samples.last(), Some(&0.0));
    assert_eq!(other, set.text(2));
    assert_eq!(original, std::fs::read(set.scratch.path(OPEN)).unwrap());
    assert_eq!(index(set.app.document().unwrap().composer.hitsounds()).len(), 1);
}

#[test]
fn choke_copy_and_generate_agree_and_refuse_changed_input() {
    let set = hats("choke-copy-generate");
    let source = output::Source::from_document(set.app.document().unwrap());
    let copy = || output::copy(&source, &set.targets[..1], &CopyOptions::default(), &|| false);
    let generate = || output::generate(&source, &|| false);
    let first = copy().unwrap();
    let second = generate().unwrap();
    assert_eq!(first.pending.len(), 1);
    assert_eq!(second.pending.len(), 1);
    assert_eq!(first.pending[0].wav_bytes(), second.pending[0].wav_bytes());
    dawsu_foundation::safe_write::write_new(&set.scratch.path(OPEN), b"changed").unwrap();
    assert!(first.verify_planned_files_for_apply().is_err());
    assert!(copy().is_err());
    assert!(generate().is_err());
}

#[test]
fn choke_rejects_retarget_and_ambiguous_nearby_lengths_without_leaking_claims() {
    let mut set = hats("choke-retarget");
    let composer = &mut set.app.doc_session.document.as_mut().unwrap().composer;
    let lane = composer.hitsounds().moments()[0].hits().next().unwrap().clone();
    composer.add(1002.0, lane, 70, 0.1);
    let source = output::Source::from_document(set.app.document().unwrap());
    assert_eq!(index(&source.hits).len(), 2);
    let claims = source.pending.checked_claimed_names().unwrap();
    for copy_sample_sets in [false, true] {
        let options = CopyOptions { copy_sample_sets, ..CopyOptions::default() };
        let reason = output::copy(&source, &set.targets[..1], &options, &|| false).err().unwrap();
        assert!(reason.contains("shortened"), "{reason}");
        assert_eq!(source.pending.checked_claimed_names().unwrap(), claims);
    }
    assert!(output::generate(&source, &|| true).is_err());
    assert_eq!(source.pending.checked_claimed_names().unwrap(), claims);
}

#[test]
fn choke_repeated_archives_and_isolated_folder_use_the_reviewed_variant() {
    use dawsu_osu_format::{OszImport, OszLimits, import_osz};
    let elsewhere = Scratch::new("choke-archives");
    let mut set = hats("choke-isolated");
    let rules = set.app.document().unwrap().composer.hitsounds().choke_rules().clone();
    let source = set.app.document().unwrap().path.clone();
    set.app = Application::headless_with_projects(elsewhere.path("data"));
    set.app.request_open(source);
    wait_main(&mut set.app);
    set.app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(rules);
    let before = set.text(0);
    let destination = elsewhere.path("only");
    let options = ExportOptions {
        targets: set.targets[..1].to_vec(),
        write_mode: ExportWriteMode::HitsoundOnly,
        hitsound_only_dir: Some(destination.clone()),
        ..Default::default()
    };
    let id = set.preview_with(options);
    let name = set.plan().pending_names().pop().unwrap();
    let bytes = set.plan().pending[0].wav_bytes().to_vec();
    set.write(id);
    check_target(&destination.join("Easy.osu"), &name);
    assert_eq!(std::fs::read(destination.join(&name)).unwrap(), bytes);

    for n in 0..2 {
        let options = ExportOptions { targets: set.targets[..1].to_vec(), base: true, write_mode: ExportWriteMode::Osz, ..Default::default() };
        let id = set.preview_with(options);
        assert_eq!(set.plan().pending_names(), std::slice::from_ref(&name));
        let base = set.plan().generated_file().unwrap().file_name().unwrap().to_owned();
        let archive = elsewhere.path(&format!("out{n}.osz"));
        set.app.run_export_osz(id, archive.clone()).unwrap();
        wait_main(&mut set.app);
        assert_eq!(set.app.export_status().write_error, None);
        let songs = elsewhere.path(&format!("songs{n}"));
        std::fs::create_dir_all(&songs).unwrap();
        let OszImport::Imported { folder } = import_osz(&archive, &songs, OszLimits::default(), &|| false, &mut |_, _| {}).unwrap() else { panic!() };
        check_target(&folder.join("Easy.osu"), &name);
        check_target(&folder.join(base), &name);
        assert_eq!(std::fs::read(folder.join(&name)).unwrap(), bytes);
        assert!(!set.scratch.path(&name).exists());
        assert_eq!(set.text(0), before);
    }
}

#[test]
fn choke_named_direct_repeat_and_clear_keep_the_original_gain() {
    let source = difficulty(0, "HS", SKIN, &["256,192,1000,1,0,0:0:0:70:open.wav", "256,192,1020,1,0,0:0:0:70:pedal.wav"]);
    let target = difficulty(0, "Easy", SKIN, &["100,100,1000,1,0,0:0:0:0:"]);
    let mut set = set("choke-named-repeat", &source, &[("easy", target)], &["open.wav", "pedal.wav"]);
    let digest = dawsu_foundation::digest::sha256_hex(&std::fs::read(set.scratch.path("open.wav")).unwrap());
    let triggers = [SampleIdentity::File("pedal.wav".into())].into();
    set.app.doc_session.document.as_mut().unwrap().composer.set_choke_rules([("open.wav".into(), Rule { digest, triggers })].into());
    let id = set.preview();
    let name = set.plan().pending_names().pop().unwrap();
    set.write(id);
    check_target(&set.targets[0], &name);
    assert!(set.text(0).contains(&format!(":{name}")));
    let first = set.text(0);
    let id = set.preview();
    assert!(set.plan().pending.is_empty());
    set.write(id);
    assert_eq!(set.text(0), first);
    set.app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(Default::default());
    let id = set.preview();
    set.write(id);
    check_target(&set.targets[0], "open.wav");
}

#[test]
fn choke_reviewed_variant_loses_its_slot_before_publication() {
    let set = hats("choke-lost-slot");
    let source = output::Source::from_document(set.app.document().unwrap());
    let plan = output::copy(&source, &set.targets[..1], &CopyOptions::default(), &|| false).unwrap();
    let name = plan.pending_names().pop().unwrap();
    let mut rival = source.pending.clone();
    rival.add(&name, b"another project").unwrap();
    let error = plan.verify_planned_files_for_apply().unwrap_err();
    rival.release(&name);
    assert!(error.contains("claimed"), "{error}");
    assert!(!set.scratch.path(&name).exists());
}

#[test]
fn choke_direct_reopen_hides_only_new_unchanged_output_rows() {
    // Keep pending WAVs outside the mapset scanned for sample lanes.
    let data = Scratch::new("choke-hidden-data");
    let mut set = hat_mapset("choke-hidden");
    let source = set.app.document().unwrap().path.clone();
    let reopen = |app: &mut Application| {
        *app = Application::headless_with_projects(data.dir().to_owned());
        app.request_open(source.clone());
        wait_main(app);
        assert_eq!(app.error(), None);
    };
    reopen(&mut set.app);
    apply_hat_rule(&mut set);
    // On first open a gameplay difficulty hides every unused lane, regardless of export ownership.
    set.app.save_session().unwrap();
    let rows = |app: &Application| {
        let hits = app.document().unwrap().composer.hitsounds();
        hits.lanes().iter().filter(|l| !hits.is_lane_hidden(&l.identity)).map(|l| l.identity.clone()).collect::<BTreeSet<_>>()
    };
    let before = rows(&set.app);
    let id = set.preview();
    let name = set.plan().pending_names().pop().unwrap();
    let variant = dawsu_hitsounding::rules::read_sample_file_name(&name).unwrap();
    set.write(id);
    assert_eq!(rows(&set.app), before);
    reopen(&mut set.app);
    crate::tests::drop_unsaved(&mut set.app);
    assert!(set.app.document().unwrap().export_outputs.contains(&variant));
    assert_eq!(rows(&set.app), before);
    let replacement = dawsu_export::mixdown::encode_wav16(&[0.75; 4096]).unwrap();
    dawsu_foundation::safe_write::write_new(&set.scratch.path(&name), &replacement).unwrap();
    reopen(&mut set.app);
    assert!(!set.app.document().unwrap().export_outputs.contains(&variant));
    let mut expected = before;
    expected.insert(variant);
    assert_eq!(rows(&set.app), expected);
}

#[test]
fn choke_export_preserves_the_other_role_and_publishes_no_intermediate_cut() {
    let source = difficulty(0, "HS", SKIN, &["256,192,1000,1,8,2:2:3:70:", "256,192,1030,1,0,2:0:4:70:"]);
    let target = difficulty(0, "Easy", SKIN, &["100,100,1000,1,0,0:0:0:0:"]);
    let mut set = set("choke-with-clap", &source, &[("easy", target)], &[OPEN, "soft-hitclap3.wav", "soft-hitnormal4.wav"]);
    let bytes = |name| std::fs::read(set.scratch.path(name)).unwrap();
    let clap = bytes("soft-hitclap3.wav");
    let digest = dawsu_foundation::digest::sha256_hex(&bytes(OPEN));
    let composer = &mut set.app.doc_session.document.as_mut().unwrap().composer;
    let triggers = composer.hitsounds().moments()[1].hits().cloned().collect();
    composer.set_choke_rules([(OPEN.into(), Rule { digest, triggers })].into());
    let id = set.preview();
    let staged = set.plan().pending.len() + set.plan().mixes.len();
    assert_eq!(staged, 2, "one shared index with a cut normal and an untouched clap");
    set.write(id);
    let doc = crate::Document::read(&set.targets[0]).unwrap();
    let hits = doc.composer.hitsounds();
    let moment = &hits.moments()[0];
    assert_eq!(moment.hits().count(), 2);
    for lane in moment.hits() {
        let SampleIdentity::File(name) = hits.lane(lane).unwrap().plays_as() else { panic!("no file for {lane:?}") };
        assert_eq!(moment.hit_volume(lane), 70);
        if name.contains("hitclap") {
            assert_eq!(std::fs::read(set.scratch.path(&name)).unwrap(), clap);
        } else {
            assert!(name.contains("hitnormal"));
            let cut = dawsu_audio::decode(&set.scratch.path(&name)).unwrap();
            assert_eq!(cut.samples.len(), 1440 * 2);
            assert_eq!(cut.samples.last(), Some(&0.0));
        }
    }
}

#[test]
fn choke_manifest_failure_restores_every_target_and_removes_the_variant() {
    let mut set = hats("choke-rollback");
    let before = [0, 1, 2].map(|i| set.text(i));
    let id = set.preview();
    let name = set.plan().pending_names().pop().unwrap();
    dawsu_foundation::safe_write::write_new(&set.app.shell.data_root.join("fail-manifest-commit"), b"blocked").unwrap();
    set.app.run_export(id).unwrap();
    wait_main(&mut set.app);
    assert!(set.app.export_status().write_error.unwrap().contains("manifest"));
    assert_eq!([0, 1, 2].map(|i| set.text(i)), before);
    assert!(!set.scratch.path(&name).exists());
    assert!(set.app.document().unwrap().pending.checked_claimed_names().unwrap().is_empty());
}

#[test]
fn choke_rendered_tick_uses_the_shortened_source_without_publishing_a_spare_row() {
    let source = difficulty(0, "HS", SKIN, &["256,192,1000,1,0,0:0:0:70:", "256,192,1500,1,0,2:0:3:70:", "256,192,1530,1,0,2:0:4:70:"]);
    let target = difficulty(0, "Easy", SKIN, &["100,192,1000,2,0,L|300:192,1,200,0|0,0:0|0:0,0:0:0:0:"]);
    let mut set = set("choke-rendered-tick", &source, &[("easy", target)], &[OPEN, "soft-hitnormal4.wav"]);
    let digest = dawsu_foundation::digest::sha256_hex(&std::fs::read(set.scratch.path(OPEN)).unwrap());
    let composer = &mut set.app.doc_session.document.as_mut().unwrap().composer;
    let triggers = composer.hitsounds().moments()[2].hits().cloned().collect();
    composer.set_choke_rules([(OPEN.into(), Rule { digest, triggers })].into());
    let id = set.preview_with(ExportOptions { targets: set.targets.clone(), tick_policy: TickPolicy::Render, ..Default::default() });
    assert!(set.plan().pending.is_empty());
    let tick = set.plan().mix_paths().find(|p| p.to_string_lossy().contains("normal-slidertick")).unwrap().to_owned();
    set.write(id);
    let clip = dawsu_audio::decode(&tick).unwrap();
    assert_eq!(clip.samples.len() / clip.channels, 1440);
    assert!(clip.samples[0] > 0.0);
    assert_eq!(clip.samples.last(), Some(&0.0));
}
