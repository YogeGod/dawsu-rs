use super::*;
use dawsu_foundation::{Hitsound, SampleIdentity, Sound};

fn setup(scratch: &Scratch) -> Harness<'static, Native> {
    let (path, _) = copy_synthetic_multi_diff(scratch);
    let root = path.parent().unwrap();
    let map = fs::read_to_string(&path).unwrap().replace("audio.mp3", "audio.wav").replace("0,500,4,2,0,70", "0,500,4,2,1,70");
    fs::write(&path, map).unwrap();
    // A broad snare attack and a simultaneous low drum. The backing track shares
    // the 2.5 kHz band with the snare, but the low drum has very little energy there.
    for (name, hz, n) in [("audio", 95., 144000), ("soft-hitclap", 2450., 5000), ("soft-hitnormal", 155., 6000)] {
        let mut seed = hz as u32;
        let mut low = 0.;
        let mut body = 0.;
        let samples: Vec<_> = (0..n)
            .map(|i| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let noise = (seed as f32 / u32::MAX as f32) * 2. - 1.;
                low += 0.055 * (noise - low);
                body += 0.52 * (noise - body);
                let t = i as f32 / 48000.;
                let phase = std::f32::consts::TAU * t;
                let decay = (-t * 30.).exp();
                match name {
                    "audio" => 0.29 * (phase * hz).sin() + 0.16 * (phase * 2480.).sin() + 0.38 * low + 0.12 * body,
                    "soft-hitclap" => decay * (0.37 * (phase * hz).sin() + 0.18 * (phase * 225.).sin() + 0.55 * (body - low) + 0.13 * noise),
                    _ => decay * (0.6 * (phase * hz).sin() + 0.23 * (phase * 315.).sin() + 0.8 * low),
                }
            })
            .collect();
        fs::write(root.join(format!("{name}.wav")), dawsu_application::sample_checks::encode_pcm16_wav(&samples, 48000, 1).unwrap()).unwrap();
    }
    let mut h = build_harness_with_size(scratch, egui::vec2(1600., 900.));
    open_copied_map(&mut h, path);
    finish_opening(&mut h);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.run_steps(3);
    h.key_press_modifiers(CTRL, egui::Key::A);
    h.run_steps(3);
    let key = h
        .state()
        .app
        .document()
        .unwrap()
        .composer
        .selection_in_time_order()
        .into_iter()
        .find(|key| matches!(key.lane, SampleIdentity::Standard { sound: Sound::Hit(Hitsound::Clap), .. }))
        .unwrap();
    assert!(h.state().app.lane_clip(&key.lane).is_some());
    h.state_mut().app.select_hit(key, false);
    h.state_mut().app.seek(1000.);
    h.state_mut().app.set_locators(800., 2800., true);
    h.state_mut().open_mixer();
    h.run_steps(8);
    h
}
fn press(h: &mut Harness<'_, Native>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
    h.input_mut().events.push(egui::Event::PointerMoved(egui::pos2(4., 4.)));
    h.run_steps(5);
}
#[test]
fn mapper_27_kittest_rank_and_seek() {
    let scratch = Scratch::new("mapper-27");
    let mut h = setup(&scratch);
    let mut samples = vec![0.; 144000];
    for (i, v) in [(48000, 1.3), (72000, 2.), (96000, 1.6), (120000, 1.1)] {
        samples[i..i + 500].fill(v);
    }
    h.state_mut().mixer.inspection.test_pass = Some(dawsu_application::measure_test_loop(samples, 48000, 800., 2800.));
    press(&mut h, "Limiter dips");
    press(&mut h, "Measure one loop");
    let first = "#1    1.500 s    −7.0 dB";
    assert!(project_file::says(&h, first));
    crate::smoke_tests::project_file::shoot(&mut h, "mapper-27");
    press(&mut h, first);
    assert!((h.state().app.position_ms() - 1500.).abs() < 0.05);
}
#[test]
fn mapper_28_kittest_freeze_and_hide() {
    let scratch = Scratch::new("mapper-28");
    let mut h = setup(&scratch);
    let before = h.state().app.document().unwrap().composer.history.position();
    press(&mut h, "Compare hit");
    press(&mut h, "Freeze 40 ms");
    step_until(&mut h, Duration::from_secs(10), |n| n.mixer.inspection.ready);
    h.run_steps(4);
    crate::smoke_tests::project_file::shoot(&mut h, "mapper-28");
    let band = h.state().mixer.inspection.band;
    let rect = h.get_by_label("Inspect spectrum").rect();
    drag(&mut h, egui::PointerButton::Primary, rect.center(), egui::pos2(rect.left() + rect.width() * 0.32, rect.center().y));
    assert_ne!(h.state().mixer.inspection.band, band);
    press(&mut h, "Other hits");
    assert!(h.state().mixer.inspection.hidden[2]);
    press(&mut h, "Hear hit");
    assert!(project_file::says(&h, "Audio output unavailable"));
    assert_eq!(h.state().app.document().unwrap().composer.history.position(), before);
    assert!(!h.state().app.is_playing());
}
