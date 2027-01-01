//! Every hit stays in its lane. A lane that got a sound of its own plays another file than it is
//! named after, and only a link says which lane that file belongs to.

use super::*;
use crate::drum_view::{DrumMapAction, DrumView};
use dawsu_hitsounding::model::DrumStrike;

/// The lane that shows the hits of the clap lane, whatever file it plays.
fn clap_plays(app: &Application) -> SampleIdentity {
    let hits = app.document().unwrap().composer.hitsounds();
    hits.lane_slots().find_map(|(source, slot)| (*slot == clap()).then(|| source.clone())).unwrap_or_else(clap)
}

/// Gives the clap lane another sound, as a drum map with samples does.
fn give_sound(app: &mut Application, value: i16) {
    let before = clap_plays(app);
    let row = app.document().unwrap().composer.lanes.iter().position(|lane| *lane == before).unwrap();
    let sound = crate::lane_edit::stage_sample_bytes("wav", wave(value)).unwrap();
    let after = app.replace_lane_with_staged(row, sound, None).unwrap();
    assert!(after != before && after == clap_plays(app), "it plays a new file");
}

fn hit(app: &mut Application, at: usize) {
    let lane = clap_plays(app);
    app.doc_session.document.as_mut().unwrap().composer.apply("Hit", |hits| {
        hits.add_hit_with_volume(MomentId(at), lane.clone(), 45);
        assert!(hits.set_strike(MomentId(at), &lane, DrumStrike { velocity: 95, row_id: Some("snare".into()) }));
    });
}

fn times(app: &Application, lane: &SampleIdentity) -> Vec<f64> {
    app.document().unwrap().composer.hitsounds().moments().iter().filter(|m| m.has_hit(lane)).map(|m| m.time().ms()).collect()
}

/// Every lane header, by the lane it stands for, with the times of its hits.
fn on_screen(app: &Application) -> Vec<(String, Vec<f64>)> {
    let document = app.document().unwrap();
    let (rows, slots) = crate::presentation::lane_header_rows(document, &|lane| !times(app, lane).is_empty());
    let lanes = &document.composer.lanes;
    let mut shown: Vec<_> = rows.iter().map(|row| (lane_key(slots.get(row).copied().unwrap_or(&lanes[*row])), times(app, &lanes[*row]))).collect();
    shown.sort_by(|a, b| a.0.cmp(&b.0));
    shown
}

fn in_the_clap_lane(app: &Application) -> Vec<f64> {
    let shown = on_screen(app);
    shown.into_iter().find(|(name, _)| *name == lane_key(&clap())).map(|(_, times)| times).unwrap_or_default()
}

/// The rows of the open drum map with the times of their hits.
fn drum_rows(app: &mut Application) -> Vec<(Option<String>, Vec<f64>)> {
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(app);
    let rows = drums.build_view(app, true).and_then(|view| view.drum_rows).expect("a drum map");
    let lanes = app.document().unwrap().composer.lanes.clone();
    let rows = rows.into_iter().filter(|row| row.drum_row_index.is_some());
    rows.map(|row| (row.name, row.row.map(|lane| times(app, &lanes[lane])).unwrap_or_default())).collect()
}

/// What the hits are and how they were played.
fn played(app: &Application) -> Vec<(f64, String, i32, Option<DrumStrike>)> {
    let hits = app.document().unwrap().composer.hitsounds();
    let each = hits.moments().iter().flat_map(|m| m.hits().map(move |lane| (m.time().ms(), lane_key(lane), m.hit_volume(lane), m.strike(lane).cloned())));
    let mut played: Vec<_> = each.collect();
    played.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    played
}

/// The hits as the mapper left them, with a drum map whose Snare is the clap lane.
fn kit(desk: &Desk) -> Application {
    let mut app = desk.open(&desk.map);
    let map = app.document().unwrap().path.clone();
    let mut drums = DrumView::for_editor();
    drums.sync_on_document_open(&mut app);
    drums.open_or_toggle_and_sync(&mut app, &map, None, true).unwrap();
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::NewMap).unwrap();
    let key = format!("BeatmapFile|{}.wav", crate::lane_name(&clap()));
    drums.apply_action_and_sync(&mut app, &map, DrumMapAction::AssignRow { row_index: 0, lane_key: Some(key) }).unwrap();
    give_sound(&mut app, 3000);
    hit(&mut app, 0);
    assert_eq!(in_the_clap_lane(&app), [1000.0]);
    assert_eq!(drum_rows(&mut app)[0].1, [1000.0]);
    app
}

fn history(app: &mut Application) -> &mut dawsu_editor::EditHistory<dawsu_hitsounding::Hitsounds> {
    &mut app.doc_session.document.as_mut().unwrap().composer.history
}

/// The window is gone, and the next one restores its recovery copy.
fn crash_and_restore(desk: &Desk, mut app: Application, change: impl FnOnce(&mut serde_json::Value)) -> Application {
    app.refresh_recovery_edit();
    let offer = app.write_recovery_copy().unwrap().expect("a copy");
    drop(app);
    let copy = desk.scratch.path("data/recovery").join(&offer.id);
    let mut record = serde_json::from_slice(&std::fs::read(&copy).unwrap()).unwrap();
    change(&mut record);
    std::fs::write(&copy, serde_json::to_vec(&record).unwrap()).unwrap();
    let mut app = desk.window();
    app.restore_recovery(&offer.id).unwrap();
    settle(&mut app);
    app
}

#[test]
fn save_project_as_keeps_the_lanes_of_an_unsaved_and_a_saved_map() {
    for hitsounds_difficulty in [false, true] {
        let desk = Desk::new("open-project-lanes-save-as");
        let mut app = kit(&desk);
        app.set_hs_mode(hitsounds_difficulty);
        let before = (on_screen(&app), drum_rows(&mut app), played(&app));
        app.save_project_as(desk.target.clone());
        settle(&mut app);
        assert!(!app.is_dirty(), "{}", app.status());
        assert_eq!((on_screen(&app), drum_rows(&mut app), played(&app)), before, "right after saving");
        drop(app);
        let mut app = desk.open(&desk.target);
        assert_eq!((on_screen(&app), drum_rows(&mut app), played(&app)), before, "opened again");
    }

    // A saved map with more edits: Undo still goes back to its last Save.
    let desk = Desk::new("open-project-lanes-saved-map");
    let mut app = kit(&desk);
    draw(&mut app, 1250.0);
    app.save();
    settle(&mut app);
    drop(app);
    let mut app = desk.open(&desk.map);
    let saved = (on_screen(&app), drum_rows(&mut app), played(&app));
    give_sound(&mut app, 5000);
    hit(&mut app, 1);
    let before = (on_screen(&app), drum_rows(&mut app), played(&app));
    assert!(before.2.iter().any(|hit| hit.0 == 1250.0), "a hit with no object");
    app.save_project_as(desk.target.clone());
    settle(&mut app);
    assert_eq!((on_screen(&app), drum_rows(&mut app), played(&app)), before);
    assert!(history(&mut app).undo());
    assert_eq!((drum_rows(&mut app), played(&app)), (saved.1, saved.2), "Undo goes back to the last Save of the map");
    assert!(history(&mut app).redo());
    assert_eq!((on_screen(&app), drum_rows(&mut app), played(&app)), before);
    drop(app);
    let mut app = desk.open(&desk.target);
    assert_eq!((on_screen(&app), drum_rows(&mut app), played(&app)), before, "opened again");
}

#[test]
fn a_recovery_copy_keeps_hits_in_their_lanes_also_one_of_an_earlier_version() {
    let desk = Desk::new("open-project-lanes-recovery");
    let mut app = kit(&desk);
    let before = (on_screen(&app), drum_rows(&mut app), played(&app));
    let mut app = crash_and_restore(&desk, app, |_| {});
    assert_eq!((on_screen(&app), drum_rows(&mut app), played(&app)), before);
    assert!(history(&mut app).undo());
    assert!(in_the_clap_lane(&app).is_empty(), "Undo goes back to the map as it was saved");
    assert!(history(&mut app).redo());
    assert_eq!(on_screen(&app), before.0);

    // A copy of an earlier version does not say the lanes: the links of the last Save do.
    let desk = Desk::new("open-project-lanes-old-copy");
    let mut app = kit(&desk);
    app.save();
    settle(&mut app);
    hit(&mut app, 1);
    let before = on_screen(&app);
    let app = crash_and_restore(&desk, app, |record| {
        let checkpoint = &mut record["checkpoint"];
        for part in ["working", "last_save"] {
            assert!(checkpoint[part]["hits"].as_object_mut().unwrap().remove("lane_slots").is_some(), "{part}");
        }
    });
    assert_eq!(on_screen(&app), before);
    // The next copy has the Save of the old one in it, which still does not say it.
    let mut app = crash_and_restore(&desk, app, |_| {});
    assert_eq!(on_screen(&app), before);
    assert!(history(&mut app).undo());
    assert_eq!(in_the_clap_lane(&app), [1000.0]);
}

#[test]
fn a_sound_changed_after_the_last_save_replaces_the_link_of_that_save() {
    for opened_again in [false, true] {
        let desk = Desk::new("open-project-lanes-second-sound");
        let mut app = kit(&desk);
        app.save();
        settle(&mut app);
        if opened_again {
            drop(app);
            app = desk.open(&desk.map);
        }
        let sound_of_the_save = clap_plays(&app);
        assert_eq!(in_the_clap_lane(&app), [1000.0], "opened again: {opened_again}");
        give_sound(&mut app, 5000);
        hit(&mut app, 1);
        let before = (on_screen(&app), played(&app), clap_plays(&app));
        assert_eq!(in_the_clap_lane(&app), [1000.0, 1500.0]);
        assert!(history(&mut app).undo() && history(&mut app).undo());
        // After a crash, the empty file of the undone sound can show as a lane of its own.
        let with_hits = |app: &Application| on_screen(app).into_iter().filter(|(_, times)| !times.is_empty()).collect::<Vec<_>>();
        let undone = (with_hits(&app), played(&app), clap_plays(&app));
        assert_eq!((in_the_clap_lane(&app), &undone.2), (vec![1000.0], &sound_of_the_save));
        assert!(history(&mut app).redo() && history(&mut app).redo());
        let mut app = crash_and_restore(&desk, app, |_| {});
        assert_eq!((on_screen(&app), played(&app), clap_plays(&app)), before, "opened again: {opened_again}");
        assert!(history(&mut app).undo());
        assert_eq!(clap_plays(&app), undone.2, "Undo brings the sound of that Save back to the lane");
        assert_eq!((with_hits(&app), played(&app)), (undone.0, undone.1), "opened again: {opened_again}");
    }
}
