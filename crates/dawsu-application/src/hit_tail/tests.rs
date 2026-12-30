use super::*;
use crate::{
    sample_editor::tests::open_test_map,
    tests::{until, wait},
};
use dawsu_foundation::{Hitsound, Sound};
use std::fs;

fn finish(app: &mut Application) -> Result<(), String> {
    let mut result = Ok(());
    until(app, "shorten hit", |app| {
        result = app.poll_hit_tail();
        app.hit_tail().is_none_or(|tail| !tail.loading())
    });
    result
}

fn start(app: &mut Application) -> String {
    let key = app.document().unwrap().composer.hitsounds().moments()[0]
        .hits()
        .find(|lane| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. }))
        .unwrap()
        .clone();
    app.select_hit(HitKey { moment: 0, lane: key }, false);
    app.open_hit_tail().unwrap();
    finish(app).unwrap();
    app.hit_tail().unwrap().name().into()
}

#[test]
fn mapper_03_cancel_staged_and_reject_changed_source() {
    let (_scratch, mut app, path) = open_test_map("cut-cancel");
    let name = start(&mut app);
    app.render_hit_tail(true).unwrap();
    until(&mut app, "file staged", |app| app.document().unwrap().pending.checked_claimed_names().unwrap().contains(&name));
    app.cancel_hit_tail();
    until(&mut app, "claim released", |app| !app.document().unwrap().pending.checked_claimed_names().unwrap().contains(&name));
    assert_eq!(app.document().unwrap().composer.history.position(), 0);
    assert_eq!(start(&mut app), name);
    fs::write(path.with_file_name("normal-hitclap.wav"), b"changed").unwrap();
    app.render_hit_tail(true).unwrap();
    assert!(finish(&mut app).is_err());
    assert_eq!(app.document().unwrap().composer.history.position(), 0);
    assert!(app.document().unwrap().pending.get(&name).is_none());
}

#[test]
fn mapper_03_reject_reserved_sibling_and_stale_selection() {
    let (_scratch, mut app, path) = open_test_map("cut-reservation");
    let name = start(&mut app);
    let sibling = path.with_file_name("new.osu");
    fs::write(&sibling, fs::read_to_string(&path).unwrap().replace("0:0:0:0:", &format!("0:0:0:0:{name}"))).unwrap();
    app.render_hit_tail(true).unwrap();
    assert!(finish(&mut app).is_err());
    assert_ne!(start(&mut app), name);
    app.render_hit_tail(true).unwrap();
    app.doc_session.document.as_mut().unwrap().composer.selected.clear();
    assert!(finish(&mut app).is_err());
    assert_eq!(app.document().unwrap().composer.history.position(), 0);
}

#[test]
fn mapper_03_clap_keeps_role_and_undo_after_save() {
    let (scratch, mut app, path) = open_test_map("cut-save");
    let name = start(&mut app);
    let old = app.hit_tail().unwrap().input.key.clone();
    let original = app.lane_clip(&old.lane).unwrap();
    app.render_hit_tail(true).unwrap();
    finish(&mut app).unwrap();
    let new = app.document().unwrap().composer.selection_in_time_order()[0].clone();
    assert_eq!(listen::gain(&old.lane, 72), listen::gain(&new.lane, 72));
    let bytes = app.document().unwrap().pending.get(&name).unwrap().kept_bytes().unwrap();
    let kept = dawsu_audio::decode_bytes(bytes, Some("wav")).unwrap();
    assert_eq!(kept.samples.len(), 2205);
    assert_eq!(kept.samples[..1676], original.samples[..1676]);
    assert_eq!(kept.samples.last(), Some(&0.));
    app.save();
    wait(&mut app);
    assert_eq!(app.error(), None);
    assert!(!app.has_dirty_beatmap());
    let saved = fs::read(path.with_file_name(&name)).ok();
    app.go_to_history(0);
    assert_eq!(app.document().unwrap().composer.selection_in_time_order(), [old]);
    assert_eq!(fs::read(path.with_file_name(&name)).ok(), saved);
    app.go_to_history(1);
    wait(&mut app);
    assert_eq!(app.error(), None);
    assert_eq!(app.document().unwrap().composer.selection_in_time_order(), std::slice::from_ref(&new));
    drop(app);
    let mut reopened = Application::headless_with_projects(scratch.path("data"));
    crate::tests::open(&mut reopened, path);
    until(&mut reopened, "reopened sounds", |app| !app.has_active_background_jobs());
    assert!(reopened.document().unwrap().composer.hitsounds().moments()[0].has_hit(&new.lane));
    assert_eq!(reopened.lane_clip(&new.lane).unwrap().samples, kept.samples);
}

#[test]
fn mapper_03b_muted_indexed_lane_rechecks_source_before_apply() {
    let (_scratch, mut app, path) = open_test_map("rule-source");
    let lane = app.document().unwrap().composer.hitsounds().moments()[0]
        .hits()
        .find(|lane| matches!(lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. }))
        .unwrap()
        .clone();
    app.select_hit(HitKey { moment: 0, lane: lane.clone() }, false);
    app.set_lane_muted(&lane, true);
    app.open_cutoff_rules(None).unwrap();
    let settle = |app: &mut Application| {
        until(app, "rule preview", |app| {
            app.poll_cutoff_rules().unwrap();
            app.cutoff_draft().is_some_and(|d| !d.loading())
        })
    };
    settle(&mut app);
    app.toggle_cutoff_lane(lane).unwrap();
    settle(&mut app);
    assert_eq!(app.cutoff_draft().unwrap().affected, 0);
    fs::write(path.with_file_name("normal-hitclap.wav"), b"changed").unwrap();
    app.run_cutoff_rule(true).unwrap();
    settle(&mut app);
    assert!(app.cutoff_draft().unwrap().problem.is_some());
    assert!(app.document().unwrap().composer.hitsounds().choke_rules().is_empty());
    assert!(app.document().unwrap().pending.get("dawsu-cut-2.wav").is_none());
}

#[test]
fn mapper_03b_orphan_can_be_cleared_without_a_selection_and_undo_restores_it() {
    let (_scratch, mut app, _path) = open_test_map("rule-orphan");
    let orphan = "missing.wav";
    let rule = dawsu_hitsounding::choke::Rule { digest: "a".repeat(64), triggers: [SampleIdentity::File("gone.wav".into())].into() };
    assert!(app.doc_session.document.as_mut().unwrap().composer.set_choke_rules([(orphan.to_owned(), rule.clone())].into()));
    let before = app.document().unwrap().composer.history.position();
    app.open_cutoff_rules(Some(orphan.into())).unwrap();
    let draft = app.cutoff_draft().unwrap();
    assert!(draft.problem.is_some());
    assert_eq!(draft.triggers, rule.triggers);
    assert!(app.run_cutoff_rule(true).is_err());
    app.remove_cutoff_rule().unwrap();
    assert!(app.document().unwrap().composer.hitsounds().choke_rules().is_empty());
    app.go_to_history(before);
    assert_eq!(app.document().unwrap().composer.hitsounds().choke_rules()[orphan], rule);
}

#[test]
fn mapper_03b_cancel_or_change_history_drops_queued_result() {
    let (_scratch, mut app, _path) = open_test_map("rule-stale");
    let source = "normal-hitclap.wav";
    app.open_cutoff_rules(Some(source.into())).unwrap();
    app.cancel_cutoff_rules();
    app.poll_cutoff_rules().unwrap();
    assert!(app.cutoff_draft().is_none());
    app.open_cutoff_rules(Some(source.into())).unwrap();
    let rule = dawsu_hitsounding::choke::Rule { digest: "b".repeat(64), triggers: [SampleIdentity::File("other.wav".into())].into() };
    assert!(app.doc_session.document.as_mut().unwrap().composer.set_choke_rules([(source.to_owned(), rule.clone())].into()));
    assert!(app.poll_cutoff_rules().is_err());
    assert!(app.cutoff_draft().is_none());
    assert_eq!(app.document().unwrap().composer.hitsounds().choke_rules()[source], rule);
}

#[test]
fn mapper_03b_picker_omits_hidden_outputs_but_preserves_authored_hits_and_saved_rules() {
    let (_scratch, mut app, _path) = open_test_map("rule-output-lane");
    let source = "normal-hitclap.wav";
    let doc = app.doc_session.document.as_mut().unwrap();
    let lane = doc.composer.hitsounds().moments()[0]
        .hits()
        .find(|id| matches!(id, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. }))
        .unwrap()
        .clone();
    doc.recovered_outputs.insert(lane.clone());
    assert!(doc.is_rendered_lane(&lane));
    doc.composer.history.update_external(|hits| hits.restore_hidden_lanes([lane.clone()]));
    app.open_cutoff_rules(Some(source.into())).unwrap();
    assert!(app.cutoff_draft().unwrap().lanes.iter().any(|(id, _)| id == &lane));
    app.cancel_cutoff_rules();

    let doc = app.doc_session.document.as_mut().unwrap();
    doc.composer.history.update_external(|hits| {
        hits.remove_hit(dawsu_hitsounding::MomentId(0), &lane);
        hits.restore_hidden_lanes([lane.clone()]);
    });
    let rule = dawsu_hitsounding::choke::Rule { digest: "a".repeat(64), triggers: [lane.clone()].into() };
    assert!(doc.composer.set_choke_rules([("missing.wav".into(), rule.clone())].into()));
    app.open_cutoff_rules(Some("missing.wav".into())).unwrap();
    let draft = app.cutoff_draft().unwrap();
    assert!(!draft.targets.iter().any(|(name, _)| name == source));
    assert!(draft.lanes.iter().any(|(id, label)| id == &lane && label.contains("missing")));
    assert_eq!(draft.triggers, rule.triggers);
    app.remove_cutoff_rule().unwrap();
    assert!(app.open_cutoff_rules(Some(source.into())).is_err());

    let doc = app.doc_session.document.as_mut().unwrap();
    assert!(doc.composer.set_choke_rules([(source.into(), rule)].into()));
    app.open_cutoff_rules(Some(source.into())).unwrap();
    assert!(app.cutoff_draft().unwrap().problem.is_some());
    app.remove_cutoff_rule().unwrap();
}
