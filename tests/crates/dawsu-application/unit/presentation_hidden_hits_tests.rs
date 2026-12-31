use super::*;
use crate::drum_view::DrumView;
use crate::tests::open;
use dawsu_editor_composer::HitKey;
use dawsu_foundation::{CustomIndex, Hitsound, Sound};
use dawsu_test_support::Scratch;

// One circle at 1000 ms on custom index 2 (normal-hitnormal2), one plain circle at 1500 ms.
const MAP: &[u8] = b"osu file format v14\r\n\r\n[General]\r\nMode:0\r\n\r\n[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n\r\n[TimingPoints]\r\n0,500,4,1,0,70,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0,0:0:2:0:\r\n256,192,1500,1,0,0:0:0:0:\r\n";

fn opened(scratch: &Scratch) -> Application {
    let path = scratch.path("map.osu");
    std::fs::write(&path, MAP).unwrap();
    let mut app = Application::headless_persistent(scratch.path("data"));
    open(&mut app, path);
    assert!(app.document().is_some(), "{:?}", app.shell.error);
    app
}

fn index2(sound: Hitsound) -> SampleIdentity {
    SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(sound), index: CustomIndex::new(2) }
}

/// Selects the first hit on `lane`.
fn select_first(app: &mut Application, lane: &SampleIdentity) {
    let c = &mut app.doc_session.document.as_mut().unwrap().composer;
    let moment = c.hitsounds().moments().iter().position(|m| m.has_hit(lane)).expect("the index-2 hit");
    c.selected.replace([HitKey { moment, lane: lane.clone() }]);
}

/// The scene row (composer lane row) of `lane`, when the lane header list shows it.
fn shown_row(app: &Application, lane: &SampleIdentity) -> Option<usize> {
    let scene = crate::view::snapshot_scene(app, false)?;
    let row = scene.lanes.iter().position(|l| l.source_key == scene_lane_key(lane))?;
    scene.lane_order.contains(&row).then_some(row)
}

#[test]
fn default_mode_shows_a_row_for_a_custom_index_lane_with_hits() {
    let scratch = Scratch::new("hidden-hits-default-mode");
    let mut app = opened(&scratch);
    app.set_default_hitsound_mode(true);
    let lane = index2(Hitsound::Normal);
    assert!(shown_row(&app, &lane).is_some(), "the index-2 hitnormal lane has a header row in default mode");

    // The divider splits skin lanes from the rest: only the index-2 row goes under it.
    let scene = crate::view::snapshot_scene(&app, false).expect("scene");
    assert_eq!(scene.other_lane_rows, vec![shown_row(&app, &lane).unwrap()], "only the index-2 row is under the divider");
    let lanes = &app.document().unwrap().composer.lanes;
    for row in scene.lane_order.iter().filter(|row| !scene.other_lane_rows.contains(row)) {
        assert!(default_mode_skin_lane(&lanes[*row]), "a row above the divider is a skin lane: {:?}", lanes[*row]);
    }
}

/// Fix round 3 item 5: a lane a toggle adds (index-2 whistle, played by the skin whistle that
/// no hit used at open) has its sound at once, not only after a reload.
#[test]
fn a_whistle_lane_added_by_a_toggle_has_its_sound() {
    let scratch = Scratch::new("hidden-hits-toggle-sound");
    let defaults = scratch.path("defaults");
    std::fs::create_dir(&defaults).unwrap();
    let mut wave = b"RIFF\x2c\x01\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x08\x01\0\0".to_vec();
    wave.extend((0..132i16).flat_map(|i| (i * 100).to_le_bytes()));
    for name in ["normal-hitnormal.wav", "normal-hitwhistle.wav"] {
        std::fs::write(defaults.join(name), &wave).unwrap();
    }
    let path = scratch.path("map.osu");
    std::fs::write(&path, MAP).unwrap();
    let mut app = Application::headless_persistent(scratch.path("data"));
    app.shell.preferences.default_samples = defaults;
    open(&mut app, path);
    let (normal2, whistle2) = (index2(Hitsound::Normal), index2(Hitsound::Whistle));
    assert!(app.lane_clip(&normal2).is_some(), "fixture: the index-2 hitnormal plays the skin hitnormal");
    select_first(&mut app, &normal2);
    assert!(app.toggle_selection_addition(Hitsound::Whistle));
    assert!(app.lane_clip(&whistle2).is_some(), "the new whistle lane plays at once");
}

/// Fix round 3 item 3: a default-mode paste of an index-2 hit places it and says so.
#[test]
fn default_mode_paste_of_an_index_2_hit_says_pasted() {
    let scratch = Scratch::new("hidden-hits-default-paste");
    let mut app = opened(&scratch);
    app.set_default_hitsound_mode(true);
    let normal2 = index2(Hitsound::Normal);
    select_first(&mut app, &normal2);
    app.command("copy");
    app.seek(3000.0);
    app.command("paste");
    assert_eq!(app.shell.status, "Pasted 1 hit");
    let c = &app.document().unwrap().composer;
    let selected: Vec<HitKey> = c.selected.items().iter().cloned().collect();
    assert_eq!(selected.len(), 1, "the pasted hit is selected");
    let moment = &c.hitsounds().moments()[selected[0].moment];
    assert!(selected[0].lane == normal2 && moment.has_hit(&normal2) && (moment.time().ms() - 3000.0).abs() < 1.0, "the index-2 hit is at 3000 ms");
}

#[test]
fn a_whistle_added_on_an_index_2_hit_has_a_row_in_both_views() {
    let scratch = Scratch::new("hidden-hits-inspector-whistle");
    let mut app = opened(&scratch);
    let normal2 = index2(Hitsound::Normal);
    let whistle2 = index2(Hitsound::Whistle);
    select_first(&mut app, &normal2);
    assert!(app.toggle_selection_addition(Hitsound::Whistle));
    assert!(app.document().unwrap().composer.hitsounds().moments().iter().any(|m| m.has_hit(&whistle2)), "the whistle shares the hit's index");

    let row = shown_row(&app, &whistle2).expect("Hitsounds view: the index-2 whistle lane has a row");

    // The Drums view as the editor builds it, with default hitsound mode off and on.
    let path = app.document().unwrap().path.clone();
    let mut drums = DrumView::for_editor();
    drums.ensure_initialized(&mut app, &path).unwrap();
    drums.toggle(&app, &path, true).unwrap();
    for default_mode in [false, true] {
        app.set_default_hitsound_mode(default_mode);
        let row = shown_row(&app, &whistle2).unwrap_or(row);
        let shown = drums.build_view(&app, true).and_then(|view| view.drum_rows).expect("Drums view rows");
        assert!(
            shown.iter().any(|r| r.row == Some(row) || r.rows.contains(&row)),
            "Drums view (default mode {default_mode}): the index-2 whistle lane has a row: {shown:?}"
        );
    }
    assert!(shown_row(&app, &whistle2).is_some(), "default mode: the index-2 whistle lane has a row");
}

/// T3: paste onto a lane-time that has a hit tells the user what it kept.
#[test]
fn paste_tells_how_many_hits_were_already_there() {
    let scratch = Scratch::new("hidden-hits-paste-status");
    let mut app = opened(&scratch);
    let normal2 = index2(Hitsound::Normal);
    {
        // Index-2 hitnormals at 1000 and 1500 ms, both selected.
        let c = &mut app.doc_session.document.as_mut().unwrap().composer;
        c.add(1500.0, normal2.clone(), 70, 5.0);
        let keys: Vec<HitKey> = c
            .hitsounds()
            .moments()
            .iter()
            .enumerate()
            .filter(|(_, m)| m.has_hit(&normal2))
            .map(|(moment, _)| HitKey { moment, lane: normal2.clone() })
            .collect();
        assert_eq!(keys.len(), 2);
        c.selected.replace(keys);
    }
    app.command("copy");
    app.seek(1500.0);
    app.command("paste");
    assert_eq!(app.shell.status, "Pasted 1 hit · 1 already there (kept)");
    let selected = app.document().unwrap().composer.selected.items().clone();
    let moments = app.document().unwrap().composer.hitsounds().moments();
    assert_eq!(selected.len(), 1, "only the placed hit is selected");
    assert!(selected.iter().all(|key| moments[key.moment].has_hit(&key.lane)), "the selection holds real hits");
}

#[test]
fn paste_status_words() {
    use dawsu_editor_composer::PasteReport;
    assert_eq!(paste_status(PasteReport { added: 0, skipped: 0 }), None);
    assert_eq!(paste_status(PasteReport { added: 2, skipped: 0 }).as_deref(), Some("Pasted 2 hits"));
    assert_eq!(paste_status(PasteReport { added: 1, skipped: 1 }).as_deref(), Some("Pasted 1 hit · 1 already there (kept)"));
    assert_eq!(paste_status(PasteReport { added: 0, skipped: 3 }).as_deref(), Some("Pasted 0 hits · 3 already there (kept)"));
}

#[test]
fn slider_body_lanes_are_excluded_from_lane_headers_but_kept_in_composer() {
    let scratch = Scratch::new("slider-lanes-excluded-headers");
    let path = scratch.path("slider.osu");
    let slider_map = concat!(
        "osu file format v14\r\n",
        "[General]\r\nMode:0\r\n",
        "[Difficulty]\r\nSliderMultiplier:1.4\r\nSliderTickRate:1\r\n",
        "[TimingPoints]\r\n0,500,4,2,1,70,1,0\r\n",
        "[HitObjects]\r\n",
        "256,192,1000,1,0,0:0:0:0:\r\n",
        "100,100,2000,2,2,L|380:100,1,280,0|0,0:0|0:0,0:0:0:0:\r\n",
    );
    std::fs::write(&path, slider_map).unwrap();
    let wav = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x80\xbb\0\0\0w\x01\0\x02\0\x10\0data\x02\0\0\0\x00\x40";
    for name in ["soft-sliderslide.wav", "soft-sliderwhistle.wav", "soft-slidertick.wav", "drum-slidertick2.wav"] {
        std::fs::write(scratch.path(name), wav).unwrap();
    }
    let mut app = Application::headless_persistent(scratch.path("data"));
    open(&mut app, path);
    assert!(app.document().is_some(), "{:?}", app.shell.error);

    let doc_path = app.document().unwrap().path.clone();
    app.show_default_skin_lanes(&doc_path).unwrap();
    let slider_rows: Vec<usize> = app
        .document()
        .unwrap()
        .composer
        .lanes
        .iter()
        .enumerate()
        .filter_map(|(row, lane)| crate::sound_groups::is_slider_identity(lane).then_some(row))
        .collect();
    assert!(slider_rows.len() >= 3, "composer must retain sliderslide/sliderwhistle/slidertick for playback & export");

    for default_mode in [false, true] {
        app.set_default_hitsound_mode(default_mode);
        let scene = crate::view::snapshot_scene(&app, false).expect("scene");
        for &row in &slider_rows {
            assert!(!scene.lane_order.contains(&row), "slider lane {:?} must not appear in lane_order (default_mode={default_mode})", scene.lanes[row].name);
            assert_eq!(scene.lanes[row].group, None, "slider lane must not count as a hidden skin folder lane");
            assert_eq!(scene.lanes[row].index, None);
        }
        for sound in [Hitsound::Normal, Hitsound::Whistle, Hitsound::Finish, Hitsound::Clap] {
            let id = SampleIdentity::Standard { set: SampleSet::Normal, sound: Sound::Hit(sound), index: CustomIndex::new(0) };
            assert!(shown_row(&app, &id).is_some(), "regular hit lane {id:?} must stay visible (default_mode={default_mode})");
        }
    }

    std::fs::write(scratch.path("normal-sliderslide3.wav"), wav).unwrap();
    assert!(app.lane_add_candidates().iter().all(|lane| !crate::sound_groups::is_slider_identity(lane)));
    assert!(app.scan_lane_add_candidates(&doc_path).unwrap().iter().all(|lane| !crate::sound_groups::is_slider_identity(lane)));
}
