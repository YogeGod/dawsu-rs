use super::*;
use dawsu_test_support::Scratch;

fn open_test_map(scratch: &Scratch, objects: &str) -> Application {
    let map = scratch.path("Artist - Song (Me) [Hard].osu");
    let text = format!(
        "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nTitle:T\nArtist:A\nCreator:C\nVersion:Hard\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n{objects}\n"
    );
    std::fs::write(&map, text).unwrap();
    let mut app = Application::with_data_root(scratch.path("data"));
    app.request_open(map);
    crate::tests::until(&mut app, "the map", |app| !app.is_busy());
    app
}

fn moment_volumes(app: &Application) -> Vec<i32> {
    app.document().unwrap().composer.hitsounds().moments().iter().map(|m| m.reference_volume()).collect()
}

#[test]
fn volume_transform_commits_single_undo_step_and_respects_floor() {
    let scratch = Scratch::new("ctrl-transform-undo");
    let mut app = open_test_map(&scratch, "256,192,1000,1,0,0:0:0:60:\n256,192,1500,1,0,0:0:0:60:\n256,192,2000,1,0,0:0:0:60:");
    app.command("selectAll");
    assert_eq!(moment_volumes(&app), vec![60, 60, 60]);

    assert!(app.begin_volume_transform(TransformMode::TiltLeft, None));
    assert!(app.is_stroke_open());
    assert_eq!(app.active_volume_transform_mean(), Some(60.0));
    // Cannot start a second stroke while one is open.
    assert!(!app.begin_volume_transform(TransformMode::MoveVertically, None));

    app.update_volume_transform(TransformMode::TiltLeft, 20.0);
    assert_eq!(moment_volumes(&app), vec![80, 70, 60]);
    // Live mid-drag mode switch (e.g. toggling Alt) recomputes from pre-drag snapshot.
    app.update_volume_transform(TransformMode::MoveVertically, -80.0);
    assert_eq!(moment_volumes(&app), vec![5, 5, 5]);
    app.update_volume_transform(TransformMode::TiltLeft, 20.0);
    app.finish_volume_transform();

    assert!(!app.is_stroke_open());
    assert!(app.is_dirty());
    assert_eq!(moment_volumes(&app), vec![80, 70, 60]);

    // Single Ctrl+Z reverts the entire drag cleanly.
    app.command("undo");
    assert_eq!(moment_volumes(&app), vec![60, 60, 60]);
    assert!(!app.is_dirty());
}

#[test]
fn drag_and_return_to_zero_cancels_without_dirtying_or_undo_step() {
    let scratch = Scratch::new("ctrl-transform-noop");
    let mut app = open_test_map(&scratch, "256,192,1000,1,0,0:0:0:40:\n256,192,2000,1,0,0:0:0:80:");
    app.command("selectAll");

    assert!(app.begin_volume_transform(TransformMode::MoveVertically, None));
    app.update_volume_transform(TransformMode::MoveVertically, 15.0);
    assert_eq!(moment_volumes(&app), vec![55, 95]);
    app.update_volume_transform(TransformMode::MoveVertically, 0.0);
    assert_eq!(moment_volumes(&app), vec![40, 80]);
    app.finish_volume_transform();

    assert!(!app.is_dirty(), "drag-and-return must not dirty the beatmap");
    assert!(!app.is_stroke_open());
}

#[test]
fn cancel_volume_transform_restores_originals_and_preserves_selection() {
    let scratch = Scratch::new("ctrl-transform-cancel");
    let mut app = open_test_map(&scratch, "256,192,1000,1,0,0:0:0:40:\n256,192,2000,1,0,0:0:0:80:");
    app.command("selectAll");
    let sel_before = app.document().unwrap().composer.selected.items().len();

    assert!(app.begin_volume_transform(TransformMode::ScaleAroundRelativeCenter, None));
    app.update_volume_transform(TransformMode::ScaleAroundRelativeCenter, -47.5);
    assert_eq!(moment_volumes(&app), vec![60, 60]);
    app.cancel_volume_transform();

    assert!(!app.is_stroke_open());
    assert!(!app.is_dirty());
    assert_eq!(moment_volumes(&app), vec![40, 80]);
    assert_eq!(app.document().unwrap().composer.selected.items().len(), sel_before, "cancelling volume transform must preserve selection");
}

#[test]
fn stray_pointer_up_during_transform_preserves_open_stroke_and_history() {
    let scratch = Scratch::new("ctrl-transform-stray-up");
    let mut app = open_test_map(&scratch, "256,192,1000,1,0,0:0:0:50:\n256,192,2000,1,0,0:0:0:70:");
    app.command("selectAll");

    assert!(app.begin_volume_transform(TransformMode::MoveVertically, None));
    app.update_volume_transform(TransformMode::MoveVertically, 15.0);
    // Stray PointerPhase::Up must neither drop controller_stroke nor leak an open transaction.
    app.pointer(crate::PointerPhase::Up, dawsu_editor::tools::PointerInput::at(1000.0, 0));
    assert!(app.is_stroke_open(), "stray Up must not clear Transform stroke");
    app.update_volume_transform(TransformMode::MoveVertically, 20.0);
    app.finish_volume_transform();
    assert!(!app.is_stroke_open());
    assert_eq!(moment_volumes(&app), vec![70, 90]);

    app.command("undo");
    assert_eq!(moment_volumes(&app), vec![50, 70]);
    assert!(!app.is_dirty());
}

/// Fix round 1 item 1: in Default mode a transform sets the skin hits; a kept index-2 hit keeps its volume.
#[test]
fn default_mode_volume_transform_keeps_the_kept_hit_volume() {
    use dawsu_foundation::{CustomIndex, Hitsound, SampleSet, Sound};
    let scratch = Scratch::new("ctrl-transform-default-kept");
    let mut app = open_test_map(&scratch, "256,192,1000,1,0,0:0:0:60:\n256,192,2000,1,0,0:0:0:60:");
    let kept = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(Hitsound::Normal), index: CustomIndex::new(2) };
    let composer = &mut app.doc_session.document.as_mut().unwrap().composer;
    composer.default_hitsound_mode = true;
    composer.apply("fixture", |h| h.add_hit_with_volume(MomentId(0), kept.clone(), 30));
    let skin_keys: Vec<_> = (0..2)
        .map(|m| dawsu_editor_composer::HitKey { moment: m, lane: composer.hitsounds().moment(MomentId(m)).hits().find(|l| **l != kept).unwrap().clone() })
        .collect();
    composer.selected.replace(skin_keys);
    let kept_volume = |app: &Application| app.document().unwrap().composer.hitsounds().moment(MomentId(0)).hit_volume(&kept);
    let transform = |app: &mut Application| {
        assert!(app.begin_volume_transform(TransformMode::MoveVertically, None));
        app.update_volume_transform(TransformMode::MoveVertically, 20.0);
        app.finish_volume_transform();
    };

    transform(&mut app);
    assert_eq!((moment_volumes(&app), kept_volume(&app)), (vec![80, 80], 30), "skin hits selected: the kept hit keeps 30");
    app.command("undo");
    assert_eq!((moment_volumes(&app), kept_volume(&app)), (vec![60, 60], 30));
    app.command("selectAll");
    transform(&mut app);
    assert_eq!((moment_volumes(&app), kept_volume(&app)), (vec![80, 80], 50), "the kept hit selected too: it moves with them");
}
