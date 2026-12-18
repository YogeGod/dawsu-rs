//! Bulk lane edits on the selected lanes (P2-04 S2, seam 1): a header's M / S / colour / remove
//! applies to every selected lane when the clicked lane is one of them, else to that lane only.
//! Bulk remove is one undo step, skips lanes that cannot go, and never leaves history stuck.
use super::*;
use crate::lane_selection::LaneClick;

const MAP: &[u8] = b"osu file format v14\r\n[General]\r\nMode:0\r\n[TimingPoints]\r\n0,500,4,2,1,75,1,0\r\n[HitObjects]\r\n256,192,1000,1,8,0:0:0:75:\r\n256,192,2000,1,0,0:0:0:50:\r\n";

struct Fx {
    scratch: Scratch,
    app: Application,
    path: PathBuf,
    clap: SampleIdentity,
    normal: SampleIdentity,
    empty: SampleIdentity,
}

fn fixture(name: &str) -> Fx {
    let scratch = Scratch::new(name);
    let path = scratch.path("map.osu");
    std::fs::write(&path, MAP).unwrap();
    let mut app = Application::headless();
    app.doc_session.project_root = Some(scratch.path("projects"));
    open(&mut app, path.clone());
    app.reset_fresh_open_for_tests();
    let hits = app.document().unwrap().composer.hitsounds();
    let clap = dawsu_hitsounding::rules::read_sample_file_name("soft-hitclap.wav").unwrap();
    let normal = hits.moments()[1].hits().next().unwrap().clone();
    let lanes = app.document().unwrap().composer.lanes.clone();
    let has_hits = |lane: &SampleIdentity| hits.moments().iter().any(|m| m.has_hit(lane));
    let empty = lanes
        .iter()
        .find(|l| !has_hits(l) && **l != clap && !matches!(l, SampleIdentity::Standard { sound: dawsu_foundation::Sound::Slider(_), .. }))
        .unwrap()
        .clone();
    let path = path.canonicalize().unwrap();
    Fx { scratch, app, path, clap, normal, empty }
}

fn select(fx: &mut Fx, lanes: &[SampleIdentity]) {
    let shown = fx.app.document().unwrap().composer.lanes.clone();
    fx.app.select_lane(&lanes[..1], LaneClick::Plain, &shown);
    for lane in &lanes[1..] {
        fx.app.select_lane(std::slice::from_ref(lane), LaneClick::Toggle, &shown);
    }
}

fn hidden(fx: &Fx, lane: &SampleIdentity) -> bool {
    fx.app.document().unwrap().composer.hitsounds().is_lane_hidden(lane)
}

fn revision(fx: &Fx) -> u64 {
    fx.app.document().unwrap().composer.history.version()
}

#[test]
fn mute_on_a_selected_lane_mutes_the_selection_only() {
    let mut fx = fixture("bulk-mute-selected");
    let (clap, empty, normal) = (fx.clap.clone(), fx.empty.clone(), fx.normal.clone());
    select(&mut fx, &[clap.clone(), empty.clone()]);
    fx.app.mix_from_header(clap.clone(), "mute");
    assert!(fx.app.is_muted(&clap) && fx.app.is_muted(&empty));
    assert!(!fx.app.is_muted(&normal), "an unselected lane stays as it was");
    fx.app.mix_from_header(empty.clone(), "mute");
    assert!(!fx.app.is_muted(&clap) && !fx.app.is_muted(&empty), "a second M unmutes them together");
}

#[test]
fn mute_on_an_unselected_lane_mutes_only_it() {
    let mut fx = fixture("bulk-mute-unselected");
    let (clap, empty, normal) = (fx.clap.clone(), fx.empty.clone(), fx.normal.clone());
    select(&mut fx, &[clap.clone(), empty.clone()]);
    fx.app.mix_from_header(normal.clone(), "solo");
    assert!(fx.app.is_solo(&normal));
    assert!(!fx.app.is_solo(&clap) && !fx.app.is_solo(&empty));
}

/// R-P2-FU-MS-SELECTION: M on a folded row (several lanes) that is part of the lane selection
/// mutes the whole selection plus the row's own lanes; an unselected row mutes only its lanes.
#[test]
fn mute_on_a_selected_folded_row_mutes_the_whole_selection() {
    let mut fx = fixture("bulk-mute-folded-row");
    let (clap, empty, normal) = (fx.clap.clone(), fx.empty.clone(), fx.normal.clone());
    select(&mut fx, &[clap.clone(), normal.clone()]);
    fx.app.mix_row_from_header(vec![clap.clone(), empty.clone()], "mute");
    assert!(fx.app.is_muted(&clap) && fx.app.is_muted(&empty), "the row's lanes mute");
    assert!(fx.app.is_muted(&normal), "the other selected lane mutes too");
    fx.app.mix_row_from_header(vec![clap.clone(), empty.clone()], "mute");
    assert!(!fx.app.is_muted(&clap) && !fx.app.is_muted(&empty) && !fx.app.is_muted(&normal), "a second M unmutes them together");
}

#[test]
fn solo_on_an_unselected_folded_row_solos_only_its_lanes() {
    let mut fx = fixture("bulk-solo-folded-row");
    let (clap, empty, normal) = (fx.clap.clone(), fx.empty.clone(), fx.normal.clone());
    select(&mut fx, std::slice::from_ref(&normal));
    fx.app.mix_row_from_header(vec![clap.clone(), empty.clone()], "solo");
    assert!(fx.app.is_solo(&clap) && fx.app.is_solo(&empty));
    assert!(!fx.app.is_solo(&normal), "the unrelated selection stays as it was");
}

#[test]
fn colour_targets_every_selected_lane_and_is_one_undo_step() {
    let mut fx = fixture("bulk-colour");
    let (clap, empty) = (fx.clap.clone(), fx.empty.clone());
    select(&mut fx, &[clap.clone(), empty.clone()]);
    let targets = fx.app.header_targets(&clap);
    assert_eq!(targets.len(), 2);
    let keys: Vec<String> = targets.iter().map(lane_layout_key).collect();
    assert!(fx.app.set_lanes_color(&keys, Some("#ff8800")).unwrap());
    fx.app.command("undo");
    assert!(fx.app.set_lanes_color(&keys, Some("#ff8800")).unwrap(), "one undo took both colours back");
}

#[test]
fn remove_selected_lanes_is_one_undo_step() {
    let mut fx = fixture("bulk-remove");
    let (clap, empty) = (fx.clap.clone(), fx.empty.clone());
    select(&mut fx, &[clap.clone(), empty.clone()]);
    let rev = revision(&fx);
    let path = fx.path.clone();
    fx.app.delete_lanes(&path, &[clap.clone(), empty.clone()], rev).unwrap();
    assert!(hidden(&fx, &clap) && hidden(&fx, &empty));
    fx.app.command("undo");
    assert!(!hidden(&fx, &clap) && !hidden(&fx, &empty), "one undo brings both back");
    assert_eq!(fx.app.selected_lanes().len(), 2, "and they come back selected");
}

#[test]
fn bulk_remove_skips_protected_lanes_and_undo_still_works() {
    let mut fx = fixture("bulk-remove-protected");
    let (clap, normal) = (fx.clap.clone(), fx.normal.clone());
    fx.app.set_normal_protection(true);
    let rev = revision(&fx);
    let path = fx.path.clone();
    fx.app.delete_lanes(&path, &[normal.clone(), clap.clone()], rev).unwrap();
    assert!(hidden(&fx, &clap), "the clap lane goes");
    assert!(!hidden(&fx, &normal), "the protected hitnormal lane is skipped");
    assert!(fx.app.shell.status.contains("Skipped"), "the status names the skip: {}", fx.app.shell.status);
    assert!(fx.app.document().unwrap().composer.history.can_undo(), "history is not left open");
    fx.app.command("undo");
    assert!(!hidden(&fx, &clap));
    // A later edit is its own undo step again.
    let rev = revision(&fx);
    fx.app.delete_lanes(&path, std::slice::from_ref(&clap), rev).unwrap();
    fx.app.command("undo");
    assert!(!hidden(&fx, &clap));
}

#[test]
fn bulk_remove_with_a_stale_revision_changes_nothing() {
    let mut fx = fixture("bulk-remove-stale");
    let (clap, empty) = (fx.clap.clone(), fx.empty.clone());
    let rev = revision(&fx);
    let path = fx.path.clone();
    assert!(fx.app.delete_lanes(&path, &[clap.clone(), empty.clone()], rev + 1).is_err());
    assert!(!hidden(&fx, &clap) && !hidden(&fx, &empty));
    assert!(!fx.app.is_dirty());
    let _ = &fx.scratch;
}

#[test]
fn set_selection_start_lines_up_hits_on_different_lanes_in_one_step() {
    // P2-04 S3: Ctrl+Enter on the Inspector's Start (TimelineEdit::SetSelectionStart).
    let mut fx = fixture("set-selection-start");
    let (clap, normal) = (fx.clap.clone(), fx.normal.clone());
    fx.app.select_hit(HitKey { moment: 0, lane: clap.clone() }, false);
    fx.app.select_hit(HitKey { moment: 1, lane: normal.clone() }, true);
    let path = fx.app.document().unwrap().path.clone();
    fx.app.apply_timeline_edit(&path, TimelineEdit::SetSelectionStart(1500.0));
    let hits = fx.app.document().unwrap().composer.hitsounds();
    let at = |lane: &SampleIdentity| hits.moments().iter().filter(|m| m.has_hit(lane)).map(|m| m.time().ms()).collect::<Vec<_>>();
    assert!(at(&clap).contains(&1500.0), "the clap moved to 1500: {:?}", at(&clap));
    assert!(at(&normal).contains(&1500.0), "the 2000 ms normal moved to 1500: {:?}", at(&normal));
    fx.app.command("undo");
    let hits = fx.app.document().unwrap().composer.hitsounds();
    assert!(hits.moments().iter().any(|m| m.time().ms() == 2000.0 && m.has_hit(&normal)), "one undo puts it back");
}

#[test]
fn beta_remaining_delete_undo_restores_sample_for_save() {
    let scratch = Scratch::new("delete-undo-audio");
    let path = scratch.path("map.osu");
    let sample = scratch.path("voice.wav");
    wav(&sample, 3000);
    let bytes = std::fs::read(&sample).unwrap();
    std::fs::write(&path, "osu file format v14\n[TimingPoints]\n0,500,4,1,1,80,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:80:voice.wav\n").unwrap();
    let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    open(&mut app, path);
    let path = app.document().unwrap().path.clone();
    let ledger = app.document().unwrap().pending.ledger().unwrap();
    let entry = crate::pending::PendingSample { name: "voice.wav".into(), sha256: dawsu_foundation::digest::sha256_hex(&bytes) };
    // Seed ownership like a real writer, after the first-open snapshot.
    // Contention is tested separately in sweep::ownership_tests.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !app.has_original_snapshot() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
    let guard = crate::original_snapshot::lock(&app.shell.data_root, path.parent().unwrap()).unwrap();
    ledger.add(std::slice::from_ref(&entry)).unwrap();
    drop(guard);
    let lane = SampleIdentity::File("voice.wav".into());
    app.delete_mapset_samples(&path, &["voice.wav".into()]).unwrap();
    assert!(!sample.exists());
    assert!(ledger.entries().unwrap().is_empty());
    app.command("undo");
    assert_eq!(std::fs::read(&sample).unwrap(), bytes);
    assert_eq!(ledger.entries().unwrap(), [entry]);
    assert!(app.document().unwrap().composer.hitsounds().moments()[0].has_hit(&lane));
    assert!(app.lane_clip(&lane).is_some(), "undo must restore playable audio");
    app.save();
    wait(&mut app);
    assert!(app.shell.error.is_none(), "{:?}", app.shell.error);
    assert_eq!(std::fs::read(&sample).unwrap(), bytes);
    let pos = app.document().unwrap().composer.history.position();
    app.delete_mapset_samples(&path, &["voice.wav".into()]).unwrap();
    wav(&sample, 7000);
    let replacement = std::fs::read(&sample).unwrap();
    assert_ne!(replacement, bytes);
    assert!(app.undo_with_layout().is_err());
    assert_eq!(std::fs::read(&sample).unwrap(), replacement);
    assert_eq!(app.document().unwrap().composer.history.position(), pos + 1);
    std::fs::remove_file(&sample).unwrap();
    app.go_to_history(pos);
    assert_eq!(std::fs::read(&sample).unwrap(), bytes);
    assert!(app.document().unwrap().composer.hitsounds().moments()[0].has_hit(&lane));
}

fn edit_review_projects(app: &mut Application, target: &std::path::Path) {
    app.keysound.keysound_history.project_path = Some(target.to_path_buf());
    crate::keysound_session::handle(app, &serde_json::json!({"kind":"add_track","name":"Piano"})).unwrap();
    app.doc_session.document.as_mut().unwrap().composer.apply("Edit", |h| h.set_volume(dawsu_hitsounding::MomentId(0), 55));
}

#[test]
fn beta21_review_keysound_failure_keeps_saved_map() {
    let mut fx = fixture("review-keysound-collision");
    let app = &mut fx.app;
    let target = fx.scratch.path("song.dawsuks");
    edit_review_projects(app, &target);
    let path = app.document().unwrap().path.clone();
    let before = std::fs::read(&path).unwrap();
    app.review_save();
    wait(app);
    assert!(app.save_review_pending());
    std::fs::write(&target, "another project").unwrap();
    app.answer_save_review(true);
    wait(app);
    assert_ne!(std::fs::read(path).unwrap(), before);
    assert_eq!(std::fs::read_to_string(target).unwrap(), "another project");
    assert!(app.has_dirty_keysounds() && !app.document().unwrap().composer.history.is_dirty());
    assert!(app.error().is_some_and(|error| error.contains("Difficulty saved")));
}

#[test]
fn beta21_review_failed_map_write_keeps_keysounds_unsaved() {
    let mut fx = fixture("review-failed-map");
    let app = &mut fx.app;
    let target = fx.scratch.path("song.dawsuks");
    edit_review_projects(app, &target);
    app.review_save();
    wait(app);
    assert!(app.save_review_pending());
    let path = app.document().unwrap().path.clone();
    std::fs::write(&path, "changed externally").unwrap();
    app.answer_save_review(true);
    wait(app);
    assert!(app.shell.error.is_some());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "changed externally");
    assert!(!target.exists() && app.has_dirty_keysounds());
}

#[test]
fn beta_remaining_review_keysounds_waits_for_confirmation() {
    let mut fx = fixture("review-keysounds");
    let app = &mut fx.app;
    let target = fx.scratch.path("song.dawsuks");
    edit_review_projects(app, &target);
    assert!(app.has_dirty_keysounds());
    app.review_save();
    wait(app);
    assert!(!target.exists());
    assert!(app.save_review_files().unwrap().iter().any(|(_, p)| *p == target));
    app.answer_save_review(false);
    assert!(!target.exists() && app.has_dirty_keysounds());
    app.review_save();
    wait(app);
    app.answer_save_review(true);
    wait(app);
    assert!(target.exists() && !app.is_dirty(), "{:?}", app.shell.error);
}

#[test]
fn beta_remaining_hs_mix_keeps_quiet_circle() {
    let scratch = Scratch::new("hs-mix-before-quiet");
    let path = scratch.path("map.osu");
    std::fs::write(&path, "osu file format v14\n[TimingPoints]\n0,500,4,1,0,80,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:3:\n").unwrap();
    let mut app = Application::create(Preferences::default(), false, None, None, false, scratch.path("data"));
    app.doc_session.project_root = Some(scratch.path("projects"));
    wav(&scratch.path("a.wav"), 8000);
    wav(&scratch.path("b.wav"), 4000);
    open(&mut app, path.clone());
    app.set_hs_mode(true);
    let c = &mut app.doc_session.document.as_mut().unwrap().composer;
    assert_eq!(c.hitsounds().moments()[0].volume(), 3);
    c.add(500., SampleIdentity::File("a.wav".into()), 80, 0.);
    c.add(500.25, SampleIdentity::File("b.wav".into()), 40, 0.);
    // A changed loose hit at index 1 must not let an unrelated first-pass
    // change at index 1 become the expected result of read-back verification.
    let doc = app.document().unwrap();
    let mut intermediate = doc.compile_base.clone();
    let circle = intermediate.insert_hit_object("256,192,500,1,0,0:0:0:0:");
    let altered = String::from_utf8(intermediate.to_bytes()).unwrap().replace("0:0:0:3:", "0:0:0:77:");
    let altered = dawsu_osu_format::OsuFile::read(altered.into_bytes()).file;
    let dawsu_hitsounding::Decompiled::Done(target) = dawsu_hitsounding::decompile(&altered, &doc.files, &|| false, &mut |_, _| {}) else { panic!() };
    let expected = crate::document_verify::build_verify_expected(
        &doc.compile_base,
        doc.composer.hitsounds(),
        true,
        &[(500, circle)].into_iter().collect(),
        &Default::default(),
        Some(&target),
        &doc.files,
    )
    .unwrap();
    assert_eq!(expected.moments()[1].volume(), 3);
    app.save();
    wait(&mut app);
    assert!(app.shell.error.is_none() && !app.is_dirty(), "{:?}", app.shell.error);
    let result = std::fs::read_to_string(path).unwrap();
    assert!(result.contains("500,1,0,1:0:2:0:") && result.contains("1000,1,0,0:0:0:3:"), "{result}");
}
