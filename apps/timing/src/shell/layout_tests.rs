use super::*;
use egui_kittest::{Harness, kittest::Queryable};

#[test]
fn compact_header_leads_with_the_internal_difficulty_name() {
    let mut session = dawsu_timing_session::Session::silent(std::env::temp_dir().join(format!("timing-name-{}", std::process::id())));
    session.demo();
    let doc = session.song.as_mut().unwrap();
    doc.is_demo = false;
    let src = Arc::make_mut(&mut doc.source);
    src.map_path = Some("unrelated.osu".into());
    src.artist = "Test Artist".into();
    src.difficulty = "After Hours".into();
    src.difficulties = 1;
    let mut h = Harness::builder()
        .with_size([1000., 600.])
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut TimingApp| app.header(ui), TimingApp::new(session));
    h.run();
    let name = h.get_by_label("[After Hours]  •  Test Artist  •  1 difficulty").rect();
    assert!(name.right() <= h.get_by_label("Start").rect().left());
}

#[test]
fn custom_meter_fits_and_steps_local_bars_without_changing_map_steps() {
    use dawsu_timing_session::{MeterTrack, Session, Signature};
    use egui::Key;
    for (width, scale) in [(1000., 1.), (1000., 1.25), (1074., 1.5), (1224., 1.25), (1394., 1.5)] {
        let mut session = Session::silent(std::env::temp_dir().join(format!("timing-meter-layout-{}", std::process::id())));
        session.demo();
        session.set_meter_track(MeterTrack { whole: Some(Signature::plain(7, 8)), changes: vec![] }).unwrap();
        session.seek(500.);
        let mut h = Harness::builder()
            .with_size([width, 600.])
            .with_pixels_per_point(scale)
            .with_context_setup(crate::theme::apply)
            .build_ui_state(|ui, app: &mut TimingApp| app.draw(ui), TimingApp::new(session));
        h.run();
        let readout = h.get_by_label("7/8  1.1").rect();
        assert!(readout.right() < h.get_by_label("Undo").rect().left());
        let meter = h.get_by_label("Time signature and accents").rect();
        let zoom = h.get_by_label("Waveform zoom").rect();
        assert!(meter.left() >= h.get_by_label("Click").rect().right());
        assert!((meter.center().y - zoom.center().y).abs() < 2. && zoom.right() <= width - 12.);
        if width != 1000. {
            continue;
        }
        for (key, expected) in [(Key::ArrowDown, 2250.), (Key::ArrowUp, 500.), (Key::ArrowRight, 1000.)] {
            h.key_press(key);
            h.run();
            assert_eq!(h.state().session.player.position_ms(), expected);
        }
        h.key_press(Key::M);
        h.run();
        assert!(h.state().meter_editor.is_some());
        h.key_press(Key::ArrowDown);
        h.run();
        assert_eq!(h.state().session.player.position_ms(), 1000.);
        h.key_press(Key::Escape);
        h.run();
        assert!(h.state().meter_editor.is_none());
        h.get_by_label("Time signature and accents").click();
        h.run();
        assert!(h.state().meter_editor.is_some());
    }
}

#[test]
fn picker_remembers_difficulty_with_artist_and_title_for_both_outputs() {
    let root = std::env::temp_dir().join(format!("timing-picker-{}", std::process::id()));
    for kind in [Pick::Archive, Pick::Map] {
        let mut app = TimingApp::new(dawsu_timing_session::Session::silent(root.clone()));
        app.session.demo(); // Demo rejects the actual write.
        app.sync_song();
        app.open_preview();
        let p = app.preview.as_mut().unwrap();
        p.artist = "Artist".into();
        p.title = "Title".into();
        p.difficulty = "Hard".into();
        app.reply_to_picker(kind, root.join("example"));
        app.poll_picker();
        assert_eq!(app.export_metadata, Some(("Artist".into(), "Title".into(), "Hard".into())));
        app.open_preview();
        assert_eq!(app.preview.as_ref().unwrap().difficulty, "Hard");
    }
}

#[test]
fn opening_another_song_keeps_waveform_preference_and_clears_selection() {
    let mut app = TimingApp::new(dawsu_timing_session::Session::silent(std::env::temp_dir().join(format!("timing-reset-{}", std::process::id()))));
    app.session.demo();
    app.sync_song();
    app.timeline.plain_waves = true;
    app.timeline.selection = Some((500., 1500.));
    app.session.demo();
    app.sync_song();
    assert!(app.timeline.plain_waves);
    assert_eq!(app.timeline.selection, None);
}

#[test]
fn compact_header_keeps_copy_and_edit_actions_accessible() {
    let mut session = dawsu_timing_session::Session::silent(std::env::temp_dir().join(format!("timing-icons-{}", std::process::id())));
    session.demo();
    let mut h = Harness::builder()
        .with_size([1000., 600.])
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut TimingApp| app.draw(ui), TimingApp::new(session));
    h.run();
    let row = ["Open", "Play", "Undo", "Redo", "Copy red lines", "Re-time...", "Export..."].map(|label| h.get_by_label(label).rect());
    for pair in row.windows(2) {
        assert!(pair[0].right() <= pair[1].left() && (pair[0].center().y - pair[1].center().y).abs() < 2., "{row:?}");
    }
}

#[test]
fn edits_at_song_start_skip_the_beat_before_audio() {
    use dawsu_timing_session::{Edit, Session};
    use egui::Key;

    for key in [Some(Key::Enter), Some(Key::L), Some(Key::Num1), None] {
        let mut session = Session::silent(std::env::temp_dir().join(format!("timing-start-{}", std::process::id())));
        session.demo();
        session.edit(Edit::Shift { delta_ms: -20 });
        session.seek(0.);
        let mut h = Harness::builder()
            .with_size([1280., 720.])
            .with_context_setup(crate::theme::apply)
            .build_ui_state(|ui, app: &mut TimingApp| app.draw(ui), TimingApp::new(session));
        h.run();
        if let Some(key) = key {
            h.key_press(key);
        } else {
            h.get_by_label("Beat 1 is here").click();
        }
        h.run();
        let session = &h.state().session;
        let marks = &session.song.as_ref().unwrap().sheet.marks;
        assert!(marks.iter().any(|m| m.time_ms == 480. && m.locked == (key == Some(Key::L))), "{key:?}");
        assert_eq!(session.player.position_ms(), 0.);
    }
}

#[test]
fn start_actions_and_loaded_controls_fit_desktop_widths() {
    for size in [[1000., 600.], [1280., 720.], [1440., 810.], [1600., 900.]] {
        let session = dawsu_timing_session::Session::silent(std::env::temp_dir().join(format!("timing-layout-{}", std::process::id())));
        let mut h = Harness::builder()
            .with_size(size)
            .with_context_setup(crate::theme::apply)
            .build_ui_state(|ui, app: &mut TimingApp| app.draw(ui), TimingApp::new(session));
        h.run();
        let _ = h.get_by_label("dawsu! Timing");
        let actions = ["Open song or map", "Open folder", "Try example"].map(|s| h.get_by_label(s).rect());
        assert!(actions[0].left() > 0. && actions[2].right() < size[0] && actions[2].bottom() < size[1]);
        for pair in actions.windows(2) {
            assert!(pair[0].right() < pair[1].left() && (pair[0].center().y - pair[1].center().y).abs() < 1.);
        }
        h.get_by_label("Try example").click();
        h.run();
        for row in [["Start", "Loop", "Stop", "Play", "Export..."], ["Song volume", "Click volume", "50%", "Tap  T", "Follow"]] {
            let rects = row.map(|s| h.get_by_label(s).rect());
            for pair in rects.windows(2) {
                assert!(
                    pair[0].right() <= pair[1].left() && pair[1].right() <= size[0] && (pair[0].center().y - pair[1].center().y).abs() < 2.,
                    "{size:?} {row:?} {rects:?}"
                );
            }
        }
    }
}
