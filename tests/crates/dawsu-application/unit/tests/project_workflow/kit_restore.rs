use super::*;
use std::fs;

#[test]
fn failed_unused_kit_restore_preserves_the_project_until_reopen() {
    let scratch = Scratch::new("unused-kit-restore");
    let (mut app, map, _) = two_layers_in(&scratch, true, Some(scratch.path("data")));
    let doc = app.doc_session.document.as_mut().unwrap();
    doc.drum_map_json = Some(
        r#"{"Id":"da570001-0000-4000-8000-000000000001","Name":"Kit","Rows":[
        {"Id":"da570002-0000-4000-8000-000000000001","Name":"Kick R","LaneKey":"BeatmapFile|normal-hitnormal2.wav","SlotKey":"Skin|normal-hitnormal2"}
        ]}"#
        .into(),
    );
    doc.drum_view_enabled = Some(true);
    let sample = doc.pending.get("normal-hitnormal2.wav").unwrap().path.clone();
    save_through_summary(&mut app, scratch.path("backups"));
    let project = app.doc_session.project.as_ref().unwrap().path().to_owned();
    let original = fs::read(&sample).unwrap();
    let chart = fs::read(&map).unwrap();
    let settings = fs::read(&project).unwrap();
    assert_eq!(stored(&app).pending_samples.unwrap().len(), 1);
    drop(app);
    let fresh = || {
        let mut app = Application::headless_with_projects(scratch.path("data"));
        app.doc_session.project_root = Some(scratch.path("projects"));
        open(&mut app, map.clone());
        app
    };
    for changed in [false, true] {
        if changed {
            fs::write(&sample, wave(123)).unwrap();
        } else {
            fs::rename(&sample, scratch.path("offline.wav")).unwrap();
        }
        let mut broken = fresh();
        broken.editor_view.cycle = !broken.editor_view.cycle;
        broken.save_session().unwrap();
        assert_eq!(fs::read(&project).unwrap(), settings);
        broken.doc_session.document.as_mut().unwrap().composer.apply("Change the circle volume", |hits| {
            hits.set_volume(dawsu_hitsounding::MomentId(0), 42);
        });
        broken.autosave_recovery_now();
        assert!(broken.recovery.autosave_id.is_some());
        broken.save_with_backups(scratch.path("backups"));
        wait(&mut broken);
        assert!(broken.error().is_some_and(|error| error.contains("normal-hitnormal2.wav")), "{:?}", broken.error());
        assert!(broken.is_dirty());
        assert_eq!(fs::read(&map).unwrap(), chart);
        assert_eq!(fs::read(&project).unwrap(), settings);
        drop(broken);
        fs::write(&sample, &original).unwrap();
        let mut restored = fresh();
        drop_unsaved(&mut restored);
        assert!(restored.document().unwrap().project_save_block.is_none());
        assert_eq!(restored.clip_for_lane(&hitnormal(2)).unwrap().samples, [0.5]);
    }
}
