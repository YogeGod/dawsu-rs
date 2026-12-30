use super::*;
use dawsu_foundation::{Hitsound, SampleSet};

#[test]
fn numbered_skin_reload_keeps_seven_until_a_file_competes() {
    let s = Scratch::new("numbered-skin-reload");
    let (mut source, mut view) = setup(&s, "A", None);
    let map = source.document().unwrap().path.clone();
    let target = crate::drum_library::drum_osu_target(SampleSet::Drum, Hitsound::Normal, 7);
    let key = source.ensure_drum_target_lane(&target).unwrap();
    view.apply_action_and_sync(&mut source, &map, DrumMapAction::AssignRow { row_index: 0, lane_key: Some(key) }).unwrap();
    let path = s.path("Skin.dawsukit");
    source.save_drum_kit(&view, "Skin".into(), Some(path.clone())).unwrap();
    finish(&mut source, &mut view).unwrap();

    let (mut app, mut drums) = setup(&s, "B", None);
    let map = app.document().unwrap().path.clone();
    for (pass, expected) in [7, 7, 7, 2, 2, 3].into_iter().enumerate() {
        if pass == 2 {
            app.save_with_backups(s.path("backups"));
            crate::tests::wait(&mut app);
            if app.save_problem_review() {
                app.answer_save_review(true);
                crate::tests::wait(&mut app);
            }
            assert!(!app.is_dirty());
            assert!(app.error().is_none(), "{:?}", app.error());
            drop(app);
            app = Application::headless_with_projects(s.path("data"));
            open(&mut app, map.clone());
            drums = DrumView::for_editor();
            drums.sync_on_document_open(&mut app);
            drums.ensure_initialized(&mut app, &map).unwrap();
            assert_eq!(drums.kit_for(app.document().unwrap()).unwrap().preset.rows[0].lane.as_deref(), Some("Skin|drum-hitnormal7"));
        }
        if pass == 3 {
            fs::write(s.path("B/drum-hitnormal7.wav"), wav16(44100, 1, &[900; 128])).unwrap();
        }
        if pass == 5 {
            fs::write(s.path("B/Sibling.osu"), MAP.replace("4,1,0,100", "4,1,2,100")).unwrap();
        }
        app.open_drum_kit(&drums, path.clone()).unwrap();
        finish(&mut app, &mut drums).unwrap();
        let plan = &app.jobs.async_jobs.drum_kits.preview.as_ref().unwrap().plan;
        let lane = &plan.kit.lanes[&plan.kit.map.rows[0].id];
        assert_eq!(lane.file, None);
        assert_eq!(lane.identity, crate::drum_library::drum_osu_target(SampleSet::Drum, Hitsound::Normal, expected), "pass {pass}: {:?}", plan.changes);
        app.confirm_drum_kit(&drums).unwrap();
        finish(&mut app, &mut drums).unwrap();
    }
}
