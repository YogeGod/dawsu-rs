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

fn bound_skin(s: &Scratch) -> drum_kit::DrumKit {
    use crate::drum_library::drum_osu_target;
    let (source, drums) = setup(s, "A", Some(500));
    let mut kit = files::capture(&source, &drums, "Skin".into(), &source.kit_token(&drums).unwrap()).unwrap();
    let backing = drum_osu_target(SampleSet::Drum, Hitsound::Normal, 7);
    let clap = |n| drum_osu_target(SampleSet::Soft, Hitsound::Clap, n);
    kit.map.rows.truncate(1);
    let row = &mut kit.map.rows[0];
    row.lane = Some("Skin|drum-hitnormal7".into());
    row.slot = Some("Skin|soft-hitclap2".into());
    kit.lanes = [(row.id.clone(), drum_kit::KitLane { identity: backing, slot: Some(clap(2)), file: None })].into();
    kit.audio.clear();
    kit
}

#[test]
fn numbered_skin_remap_requires_an_exclusive_compatible_slot() {
    use crate::drum_library::drum_osu_target;
    let s = Scratch::new("numbered-skin-reservations");
    let kit = bound_skin(&s);
    let backing = drum_osu_target(SampleSet::Drum, Hitsound::Normal, 7);
    let clap = |n| drum_osu_target(SampleSet::Soft, Hitsound::Clap, n);
    let mut dest = drum_kit::Occupancy::default();
    dest.reserved.insert(clap(2));
    let planned = |dest: &drum_kit::Occupancy| drum_kit::plan(&kit, dest).unwrap().kit.lanes[&kit.map.rows[0].id].slot.clone();
    for prior in [drum_osu_target(SampleSet::Drum, Hitsound::Clap, 5), drum_osu_target(SampleSet::Soft, Hitsound::Normal, 5)] {
        dest.bindings.insert(backing.clone(), prior);
        assert_eq!(planned(&dest), Some(clap(3)));
    }
    dest.bindings.insert(backing, clap(5));
    dest.indexes.insert(5);
    assert_eq!(planned(&dest), Some(clap(3)));
    dest.indexes.clear();
    dest.reserved.insert(clap(5));
    assert_eq!(planned(&dest), Some(clap(3)));
    dest.reserved.remove(&clap(5));
    dest.bindings.insert(clap(8), clap(5));
    assert_eq!(planned(&dest), Some(clap(3)));
}

#[test]
fn numbered_skin_keeps_its_confirmed_remap_until_the_slot_is_taken() {
    use crate::drum_library::drum_osu_target;
    let s = Scratch::new("numbered-skin-slot");
    let kit = bound_skin(&s);
    let backing = drum_osu_target(SampleSet::Drum, Hitsound::Normal, 7);
    let clap = |n| drum_osu_target(SampleSet::Soft, Hitsound::Clap, n);
    let path = s.path("Skin.dawsukit");
    fs::write(&path, drum_kit::encode(&kit).unwrap()).unwrap();
    let (mut app, mut drums) = setup(&s, "B", Some(900));
    for _ in 0..2 {
        app.open_drum_kit(&drums, path.clone()).unwrap();
        finish(&mut app, &mut drums).unwrap();
        let plan = &app.jobs.async_jobs.drum_kits.preview.as_ref().unwrap().plan;
        let lane = &plan.kit.lanes[&plan.kit.map.rows[0].id];
        assert_eq!(lane.slot, Some(clap(3)), "{:?}", plan.changes);
        assert_eq!(lane.identity, backing);
        app.confirm_drum_kit(&drums).unwrap();
        finish(&mut app, &mut drums).unwrap();
        assert_eq!(app.document().unwrap().composer.hitsounds().lane_slot(&backing), Some(&clap(3)));
    }

    fs::write(s.path("B/soft-hitclap3.wav"), wav16(44100, 1, &[600; 128])).unwrap();
    app.open_drum_kit(&drums, path).unwrap();
    finish(&mut app, &mut drums).unwrap();
    let plan = &app.jobs.async_jobs.drum_kits.preview.as_ref().unwrap().plan;
    let lane = &plan.kit.lanes[&plan.kit.map.rows[0].id];
    assert_eq!(lane.slot, Some(clap(4)));
    assert_ne!(lane.identity, backing);
}
