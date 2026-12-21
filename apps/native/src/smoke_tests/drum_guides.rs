use super::*;
use crate::timeline_paint::drum_guides::Guides;

#[test]
fn guide_controls_leave_transport_history_and_snap_untouched() {
    let _guard = warp_snapshot_guard();
    let scratch = Scratch::new("drum-guide-gestures");
    let song = scratch.path("song.wav");
    media_browser::write_wav(&song, 48_000, 1, 16, 96_000);
    let mut wav = std::fs::read(&song).unwrap();
    for (i, sample) in wav[44..].as_chunks_mut::<2>().0.iter_mut().enumerate() {
        if !(24_000..26_000).contains(&i) && !(60_000..62_000).contains(&i) {
            sample.fill(0);
        }
    }
    std::fs::write(&song, &wav).unwrap();
    let map = scratch.path("guide.osu");
    std::fs::write(
        &map,
        "osu file format v14\n[General]\nAudioFilename: song.wav\nMode: 0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n",
    )
    .unwrap();
    let mut h = build_harness(&scratch);
    open_copied_map(&mut h, map);
    step_until(&mut h, Duration::from_secs(15), |n| n.app.active_wave_levels().is_some());
    h.run_steps(3);
    let snapshot =
        |n: &Native| (n.app.position_ms(), n.app.document().unwrap().composer.history.version(), n.app.snap_playhead_ms(1117., false), total_hits(n));
    let before = snapshot(h.state());
    h.get_by_label("Kick").click();
    h.run_steps(2);
    h.get_by_label("Snare").click_modifiers(CTRL);
    h.run_steps(2);
    let guides = Guides::read(&h.ctx);
    assert!(guides.visible(0) && guides.visible(1) && !guides.visible(2));
    let open_settings = |h: &mut egui_kittest::Harness<'_, Native>| {
        let pos = h.get_by_label("Hats").rect().center();
        h.event(egui::Event::PointerMoved(pos));
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
            h.step();
        }
        h.run_steps(3);
    };
    open_settings(&mut h);
    h.get_by_label("Extend guides through lanes").click();
    h.run_steps(3);
    assert!(Guides::read(&h.ctx) != guides);
    if h.query_by_label("Reset drum guides").is_none() {
        open_settings(&mut h);
    }
    h.get_by_label("Reset drum guides").click();
    h.run_steps(3);
    assert!(Guides::read(&h.ctx) == Guides::default());
    // A new WAV in the watched mapset updates history independently of the guide controls.
    let external = Scratch::new("guide-external-stem");
    let stem = external.path("stem.wav");
    wav[44..].fill(0);
    for i in 36_000..38_000 {
        let sample = ((i as f32 * 0.012).sin() * 20000.) as i16;
        wav[44 + i * 2..46 + i * 2].copy_from_slice(&sample.to_le_bytes());
    }
    std::fs::write(&stem, &wav).unwrap();
    let original = h.state().app.active_song_clip().unwrap();
    h.state_mut().app.load_drum_stem(stem);
    step_until(&mut h, Duration::from_secs(15), |n| n.app.has_drum_stem());
    h.state_mut().app.toggle_monitor_stem();
    step_until(&mut h, Duration::from_secs(15), |n| n.view.cache.wave_mipmap.as_ref().is_some_and(|m| m.3.stem_guides.is_some()));
    assert!(std::sync::Arc::ptr_eq(&original, &h.state().app.active_song_clip().unwrap()));
    for zoom in [1.0, 3.0, 6.0] {
        h.state_mut().view.ms_per_px = zoom;
        h.run_steps(2);
        let view = &h.state().view;
        let (scale, hits) = view.cache.wave_mipmap.as_ref().unwrap().3.guide_lines(2000.);
        let times: Vec<_> = hits.iter().map(|t| (t.bin as f64 + 0.5) * scale + t.correction_ms).collect();
        assert!(times.iter().any(|t| (t - 750.).abs() < 15.), "{times:?}");
        assert!(times.iter().all(|t| *t > 720. && *t < 820.), "{times:?}");
    }
    h.state_mut().app.clear_drum_stem();
    h.run_steps(2);
    assert!(h.state().view.cache.wave_mipmap.as_ref().unwrap().3.stem_guides.is_none());
    assert_eq!(snapshot(h.state()), before);
    assert!(!h.state().app.is_stroke_open());
}
