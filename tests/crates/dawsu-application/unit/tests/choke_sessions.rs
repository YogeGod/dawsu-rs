use super::*;
use dawsu_hitsounding::choke::{Rule, Rules};
use std::fs;

fn current(app: &Application) -> &Rules {
    app.document().unwrap().composer.hitsounds().choke_rules()
}

fn change(app: &mut Application, rules: Rules) {
    assert!(app.doc_session.document.as_mut().unwrap().composer.set_choke_rules(rules));
    app.refresh_recovery_edit();
}

#[test]
fn choke_sessions_restore_baked_save_then_unsaved_removal_and_undo() {
    let scratch = Scratch::new("recover-baked-hat");
    let source = dawsu_test_support::wav16(48000, 1, &[900; 9600]);
    fs::write(scratch.path("open.wav"), &source).unwrap();
    fs::write(scratch.path("pedal.wav"), wave(200)).unwrap();
    let rules = Rules::from([(
        "open.wav".into(),
        Rule { digest: dawsu_foundation::digest::sha256_hex(&source), triggers: [SampleIdentity::File("pedal.wav".into())].into() },
    )]);
    let (mut app, map) = open_text(
        &scratch,
        "hat.osu",
        concat!(
            "osu file format v14\n\n[TimingPoints]\n0,500,4,1,1,70,1,0\n\n[HitObjects]\n",
            "100,100,1000,1,0,0:0:0:0:open.wav\n100,100,1050,1,0,0:0:0:0:pedal.wav\n"
        ),
    );
    change(&mut app, rules.clone());
    app.save();
    wait(&mut app);
    if app.save_review_pending() {
        app.answer_save_review(true);
        wait(&mut app);
    }
    assert!(app.shell.error.is_none() && !app.is_dirty(), "{:?}", app.shell.error);
    assert!(!fs::read_to_string(&map).unwrap().contains(":open.wav"));
    change(&mut app, Rules::new());
    let offer = app.write_recovery_copy().unwrap().unwrap();
    let path = scratch.path("data/recovery").join(&offer.id);
    let bytes = fs::read(&path).unwrap();
    let mut record: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(record["version"], 3);
    assert_eq!(record["checkpoint"]["working"]["hits"]["choke_rules"], serde_json::json!([]));
    assert!(record["checkpoint"]["last_save"]["projected"].is_object());
    for version in [2, 99] {
        record["version"] = version.into();
        let bad = serde_json::to_vec(&record).unwrap();
        fs::write(&path, &bad).unwrap();
        assert!(crate::recovery::read_copy(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), bad);
    }
    fs::write(&path, &bytes).unwrap();
    app.save_session().unwrap();
    drop(app);
    let mut restored = Application::headless_with_projects(scratch.path("data"));
    restored.restore_recovery(&offer.id).unwrap();
    wait(&mut restored);
    assert!(restored.shell.error.is_none(), "{:?}", restored.shell.error);
    assert!(current(&restored).is_empty());
    restored.command("undo");
    assert_eq!(current(&restored), &rules);
    assert!(restored.document().unwrap().composer.hitsounds().moments().iter().any(|m| m.has_hit(&SampleIdentity::File("open.wav".into()))));
    restored.command("redo");
    assert!(current(&restored).is_empty());
    restored.close_document();
    let mut reopened = Application::headless_with_projects(scratch.path("data"));
    open(&mut reopened, map.clone());
    drop_unsaved(&mut reopened);
    assert_eq!(current(&reopened), &rules);
    reopened.reload_from_disk();
    wait(&mut reopened);
    assert_eq!(current(&reopened), &rules);
    let sibling = map.with_file_name("other.osu");
    fs::write(&sibling, fs::read(&map).unwrap()).unwrap();
    open(&mut reopened, sibling);
    assert!(current(&reopened).is_empty());
    open(&mut reopened, map.clone());
    let mut changed = fs::read_to_string(&map).unwrap();
    changed.push_str("\n100,100,1500,1,0,0:0:0:0:pedal.wav\n");
    fs::write(&map, &changed).unwrap();
    let generation = reopened.document_generation();
    reopened.spawn_live_sync_disk_parse();
    until(&mut reopened, "Live Sync merge", |app| {
        app.poll_live_sync_disk_merge();
        app.document_generation() != generation
    });
    let hits = reopened.document().unwrap().composer.hitsounds();
    assert!(hits.moments().iter().any(|m| m.has_hit(&SampleIdentity::File("open.wav".into()))));
    assert!(hits.moments().iter().any(|m| m.time().ms() == 1500.));
    assert_eq!(current(&reopened), &rules);
    assert_eq!(fs::read(scratch.path("open.wav")).unwrap(), source);
}
