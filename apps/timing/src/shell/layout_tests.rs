use super::*;
use egui_kittest::{Harness, kittest::Queryable};

#[test]
fn compact_inspector_returns_to_review_only_when_switching_sources() {
    let mut session = dawsu_timing_session::Session::silent(std::env::temp_dir().join("timing-inspector-source"));
    session.demo();
    let first = session.song.as_ref().unwrap().source.clone();
    let mut second = first.clone();
    Arc::make_mut(&mut second).title = "Second song".into();
    let mut h = Harness::builder()
        .with_size([1000., 600.])
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut TimingApp| app.draw(ui), TimingApp::new(session));
    h.run();
    let review = h.get_by_label("Review").rect().top();
    let tempo = h.get_by_label("Set BPM").rect().top();
    for (next, select) in [(second, true), (first, false)] {
        if select {
            h.state_mut().timeline.selection = Some((2400., 14950.));
        } else {
            h.get_by_label("Sound minus").scroll_to_me();
        }
        h.run_steps(24);
        let scrolled = h.get_by_label("Set BPM").rect().top();
        assert!(scrolled < tempo);
        let before = h.state().session.player.position_ms();
        h.key_press(egui::Key::ArrowRight);
        h.run();
        assert!(h.state().session.player.position_ms() > before);
        assert_eq!(h.get_by_label("Set BPM").rect().top(), scrolled);

        h.state_mut().session.song.as_mut().unwrap().source = next;
        h.run();
        assert_eq!(h.get_by_label("Review").rect().top(), review);
    }
}

#[test]
fn analysis_shares_the_speed_row_without_moving_it() {
    let mut session = dawsu_timing_session::Session::silent(std::env::temp_dir().join("timing-analysis-row"));
    session.demo();
    let mut h = Harness::builder().with_size([1000., 600.]).with_context_setup(crate::theme::apply).build_ui_state(
        |ui, (app, busy): &mut (TimingApp, bool)| {
            app.status(ui, busy.then(|| ("Finding beats".into(), 0.42)));
        },
        (TimingApp::new(session), false),
    );
    h.run();
    let speed = h.get_by_label("100%").rect();
    h.state_mut().1 = true;
    h.run();
    assert_eq!(speed, h.get_by_label("100%").rect());
    for label in ["Cancel", "Finding beats"] {
        let rect = h.get_by_label(label).rect();
        assert!(rect.right() < h.get_by_label("25%").rect().left() && (rect.center().y - speed.center().y).abs() < 2.);
    }
}

#[test]
fn compact_toolbar_separates_monitoring_and_zoom_groups() {
    let mut session = dawsu_timing_session::Session::silent(std::env::temp_dir().join("timing-toolbar-gaps"));
    session.demo();
    let mut h = Harness::builder()
        .with_size([1000., 600.])
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut TimingApp| app.audition(ui), TimingApp::new(session));
    h.run();
    for (a, b) in [("Song volume", "Click"), ("Reset zoom", "Follow"), ("Follow", "Waveform zoom")] {
        assert!(h.get_by_label(b).rect().left() - h.get_by_label(a).rect().right() >= 5.);
    }
}

#[test]
fn click_sounds_fits_beside_accents_and_opens_by_button_or_shift_m() {
    for (width, scale) in [(1000., 1.), (1000., 1.25), (1000., 1.5), (1120., 1.25), (1260., 1.5), (1400., 1.)] {
        let mut session = dawsu_timing_session::Session::silent(std::env::temp_dir().join("timing-sound-toolbar"));
        session.demo();
        let mut h = Harness::builder()
            .with_size([width, 600.])
            .with_pixels_per_point(scale)
            .with_context_setup(crate::theme::apply)
            .build_ui_state(|ui, app: &mut TimingApp| app.draw(ui), TimingApp::new(session));
        h.run();
        let row = ["Click volume", "Time signature and accents", "Click sounds", "Tap  T", "Waveform zoom"].map(|s| h.get_by_label(s).rect());
        for pair in row.windows(2) {
            assert!(pair[0].right() <= pair[1].left() && (pair[0].center().y - pair[1].center().y).abs() < 2., "{width} {scale} {row:?}");
        }
        assert!(row[4].right() <= width - 12., "{width} {scale} {row:?}");
        if width == 1000. {
            h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::M);
            h.run();
            assert!(h.state().meter_editor.is_none());
            if scale == 1. {
                h.get_by_label("Click sounds").click();
            } else {
                h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::M);
            }
            h.run();
            assert!(h.state().meter_editor.is_some());
            assert!(h.get_by_label("Audition Strong").rect().bottom() <= 600.);
            assert!(!h.state().session.player.is_playing());
        }
    }
}

#[test]
fn beat_one_starts_an_empty_grid_even_when_snap_is_on() {
    for keyboard in [false, true] {
        let mut session = dawsu_timing_session::Session::silent(std::env::temp_dir().join("timing-first-snap"));
        session.demo();
        let doc = session.song.as_mut().unwrap();
        doc.sheet.lines.clear();
        doc.sheet.marks.clear();
        doc.beats.clear();
        session.seek(713.);
        let mut app = TimingApp::new(session);
        app.timeline.snap_enabled = true;
        let mut h =
            Harness::builder().with_size([1000., 600.]).with_context_setup(crate::theme::apply).build_ui_state(|ui, app: &mut TimingApp| app.draw(ui), app);
        h.run();
        if keyboard {
            h.key_press(egui::Key::Num1);
        } else {
            h.get_by_label("Beat 1 is here").click();
        }
        h.run();
        assert!(h.state().timeline.snap_enabled);
        let session = &h.state().session;
        assert!(session.error.is_none(), "{:?}", session.error);
        let sheet = &session.song.as_ref().unwrap().sheet;
        assert_eq!(sheet.lines.len(), 1);
        assert_eq!(sheet.lines[0].time_ms, 713.);
        assert_eq!(sheet.marks[0].time_ms, 713.);
    }
}

#[test]
fn pending_picker_blocks_accents_and_click_sounds() {
    use egui_kittest::kittest::NodeT;
    let mut session = dawsu_timing_session::Session::silent(std::env::temp_dir().join("timing-picker-accents"));
    session.demo();
    let mut app = TimingApp::new(session);
    let (_sender, receiver) = mpsc::channel();
    app.picker = Some(receiver);
    let mut h =
        Harness::builder().with_size([1440., 1000.]).with_context_setup(crate::theme::apply).build_ui_state(|ui, app: &mut TimingApp| app.draw(ui), app);
    h.run();
    for label in ["Accents", "Click sounds"] {
        assert!(h.get_by_label(label).accesskit_node().is_disabled());
    }
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::M);
    h.run();
    assert!(h.state().meter_editor.is_none());
}

#[test]
fn speed_stays_at_bottom_right_beside_long_status_messages() {
    for size in [[1000., 600.], [1440., 810.]] {
        let session = dawsu_timing_session::Session::silent(std::env::temp_dir().join("timing-speed-layout"));
        let mut h = Harness::builder()
            .with_size(size)
            .with_context_setup(crate::theme::apply)
            .build_ui_state(|ui, app: &mut TimingApp| app.draw(ui), TimingApp::new(session));
        h.run();
        let speeds = ["25%", "50%", "75%", "100%"];
        for label in speeds {
            assert!(h.query_by_label(label).is_none());
        }
        h.get_by_label("Try example").click();
        h.run();
        assert_eq!(h.state().speed, 1.);
        assert!(h.get_by_label("25%").rect().left() > size[0] - 250.);
        let message = "Long status message. ".repeat(30) + "Ready.";
        h.state_mut().session.message = message.clone();
        h.state_mut().session.error = Some("Long error ".repeat(60));
        h.run();
        let row = speeds.map(|label| h.get_by_label(label).rect());
        assert!(row[0].left() > size[0] - 250. && row[3].right() <= size[0]);
        assert!(h.get_by_label(&message).rect().right() <= row[0].left());
        assert!(h.get_by_label("Dismiss").rect().bottom() <= row[0].top());
        for rect in row {
            assert!(rect.top() >= size[1] - 40. && rect.bottom() <= size[1] && rect.height() >= 22.);
        }
        for pair in row.windows(2) {
            assert!(pair[0].right() <= pair[1].left() && (pair[0].center().y - pair[1].center().y).abs() < 1.);
        }
        for (label, speed) in speeds.into_iter().zip([0.25, 0.5, 0.75, 1.]) {
            h.get_by_label(label).click();
            h.run();
            assert_eq!(h.state().speed, speed);
            assert_eq!(h.state().session.message, message);
        }
        h.get_by_label("Dismiss").click();
        h.run();
        assert!(h.state().session.error.is_none());
        assert!(h.get_by_label("100%").rect().top() >= size[1] - 40.);
    }
}

#[test]
fn compact_loaded_header_gives_the_song_the_secondary_brand_space() {
    let mut session = dawsu_timing_session::Session::silent(std::env::temp_dir().join("timing-compact-brand"));
    session.demo();
    let mut h = Harness::builder()
        .with_size([1000., 600.])
        .with_context_setup(crate::theme::apply)
        .build_ui_state(|ui, app: &mut TimingApp| app.header(ui), TimingApp::new(session));
    h.run();
    assert!(h.query_by_label("Timing").is_none());
    assert!(h.get_by_label("dawsu!").rect().right() <= h.get_by_label("Open").rect().left());
}

#[test]
fn successful_file_exports_reuse_only_artist_and_title() {
    use dawsu_timing_session::{Line, Session};
    use std::{
        fs,
        time::{Instant, SystemTime, UNIX_EPOCH},
    };
    let id = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let root = std::env::temp_dir().join(format!("timing-next-name-{}-{id}", std::process::id()));
    let set = root.join("set");
    fs::create_dir_all(&set).unwrap();
    let audio = set.join("song.mp3");
    fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures/audio-oracle/xing-tagged.mp3"), &audio).unwrap();
    let mut app = TimingApp::new(Session::silent(root.clone()));
    app.session.open(audio);
    let start = Instant::now();
    while app.session.song.is_none() || app.session.progress().is_some() {
        app.poll_session();
        assert!(app.session.error.is_none() && start.elapsed() < Duration::from_secs(30), "{:?}", app.session.error);
        std::thread::yield_now();
    }
    app.sync_song();
    app.session.song.as_mut().unwrap().sheet.lines = vec![Line::new(0., 500., 4)];
    for (kind, path) in [(Pick::Map, set.join("copy.osu")), (Pick::Archive, root.join("copy.osz"))] {
        app.open_preview();
        let p = app.preview.as_mut().unwrap();
        p.artist = "Artist".into();
        p.title = "Title".into();
        p.difficulty = "Hard".into();
        app.reply_to_picker(kind, path.clone());
        app.poll_picker();
        assert!(app.session.export_running());
        while app.session.export_running() {
            app.poll_session();
            assert!(app.session.error.is_none() && start.elapsed() < Duration::from_secs(30), "{:?}", app.session.error);
            std::thread::yield_now();
        }
        assert!(path.is_file());
        app.open_preview();
        let p = app.preview.as_ref().unwrap();
        assert_eq!((p.artist.as_str(), p.title.as_str(), p.difficulty.as_str()), ("Artist", "Title", ""));
    }
}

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
        for row in [["Start", "Loop", "Stop", "Play", "Export..."], ["Song volume", "Click volume", "Time signature and accents", "Tap  T", "Follow"]] {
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
