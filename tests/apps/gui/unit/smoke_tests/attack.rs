use super::*;
use dawsu_application::media_pool::MediaLocation;

#[test]
fn mapper_17_attack_kittest() {
    let scratch = Scratch::new("attack-browser");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let lib = scratch.path("library");
    fs::create_dir_all(&lib).unwrap();
    for (name, hz, lead, length) in
        [("Snare bright", 880., 0, 215), ("Snare tight", 880., 14, 90), ("Snare long", 880., 0, 215), ("Rim soft", 1400., 0, 85), ("Muted", 0., 0, 0)]
    {
        let pcm: Vec<i16> = (0..14400)
            .map(|i| {
                let frame = i - lead * 48;
                if !(0..length * 48).contains(&frame) {
                    return 0;
                }
                let ms = frame as f32 / 48.;
                let phase = ms * hz * std::f32::consts::TAU / 1000.;
                let strike = (phase.cos() + 0.35 * (phase * 2.7).sin()) * (-ms / 8.).exp();
                let body = 0.32 * (phase * 0.42).cos() * (0.68 + 0.32 * (ms * 1.6).cos()) * (-ms / 65.).exp();
                ((strike + body) * 18000.) as i16
            })
            .collect();
        fs::write(lib.join(format!("{name}.wav")), dawsu_test_support::wav16(48000, 1, &pcm)).unwrap();
    }
    let mut app = Application::headless_with_projects(scratch.path("data"));
    open_without_window(&mut app, source);
    app.update_preferences(|p| {
        p.hitsound_library = Some(lib);
        p.media_auto_play = false;
        p.sample_browser_hint_seen = true;
    });
    let mut harness = build_harness_drawing(app, egui::vec2(1220., 960.), |ui, n| {
        n.app.poll();
        egui::Frame::new().fill(theme::palette().panel).inner_margin(10).show(ui, |ui| {
            if ui.available_width() < 400. {
                crate::browser::show(ui, &mut n.app, None, &mut n.browser);
            } else {
                crate::browser::window::show_wide(ui, &mut n.app, None, &mut n.browser);
            }
        });
    });
    harness.state_mut().browser.switch_location(MediaLocation::HitsoundLibrary);
    let history = harness.state().app.document().unwrap().composer.history.position();
    let wait = |h: &mut Harness<'_, Native>, count| {
        step_until(h, Duration::from_secs(8), |n| n.browser.query_cache.as_ref().is_some_and(|c| c.result.rows.len() == count))
    };
    wait(&mut harness, 5);
    harness.run_steps(3);
    harness.get_by_label("Snare bright.wav").click();
    harness.run_steps(3);
    harness.get_by_label("More…").click();
    harness.run_steps(3);
    harness.get_by_label("Same attack, shorter tail").click();
    wait(&mut harness, 2);
    harness.run_steps(3);
    let browser = &harness.state().browser;
    let rows = &browser.query_cache.as_ref().unwrap().result.rows;
    let entries = browser.source.as_ref().unwrap().entries.as_slice();
    assert_eq!(entries[rows[0].entry_index].rel_path, "Snare tight.wav");
    assert_eq!(entries[rows[1].entry_index].rel_path, "Rim soft.wav");
    assert!(rows[0].similarity > rows[1].similarity);
    assert_eq!(browser.selected_keys, ["Snare bright.wav"]);
    let report = browser.query_cache.as_ref().unwrap().attack.as_ref().unwrap();
    assert_eq!((report.unknown, report.too_long), (1, 1));
    assert!((report.matches[&rows[0].entry_index].duration_ms - 90.).abs() < 0.2);
    let scores = rows.iter().map(|r| format!("{:.0}%", f64::from(r.similarity.unwrap()) * 100.)).collect::<Vec<_>>();
    harness.get_by_label("Snare tight.wav").click();
    harness.run_steps(4);
    harness.input_mut().events.push(egui::Event::PointerGone);
    harness.run_steps(3);
    assert_eq!(harness.state().browser.selected_key.as_deref(), Some("Snare tight.wav"));
    assert!(harness.query_all_by_label("Whole hit").next().is_some());
    assert!(harness.query_all_by_label("Max audible tail").next().is_some());
    let check_layout = |h: &Harness<'_, Native>, limit: &str| {
        let viewport = h.ctx.content_rect().shrink(10.);
        let value = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, limit);
        assert_eq!(value.accesskit_node().numeric_value(), Some(100.));
        assert_rect_in_viewport(value.rect(), viewport, limit);
        let slider = h.get_by_role_and_label(egui::accesskit::Role::Slider, limit).rect();
        assert!(slider.right() <= value.rect().left());
        let attack = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, "Attack").rect();
        let whole = h.get_by_label("Whole hit").rect();
        assert_rect_in_viewport(whole, viewport, "Whole hit");
        assert!(attack.y_range().contains(whole.center().y));
        for ((name, time), score) in [("Snare tight.wav", "90 ms"), ("Rim soft.wav", "85 ms")].into_iter().zip(&scores) {
            let row = h.get_by_label(name).rect();
            assert_rect_in_viewport(row, viewport, name);
            let duration = h.get_by_label(time).rect();
            let percent = h.get_by_label(score).rect();
            assert_rect_in_viewport(duration, row, time);
            assert_rect_in_viewport(percent, row, score);
            assert!(duration.right() <= percent.left());
        }
    };
    check_layout(&harness, "Max audible tail");
    crate::smoke_tests::project_file::shoot(&mut harness, "mapper-17");
    harness.set_size(egui::vec2(320., 960.));
    harness.run_steps(5);
    check_layout(&harness, "Max audible");
    harness.get_by_label("Clear attack").click();
    wait(&mut harness, 5);
    assert_eq!(harness.state().browser.location, MediaLocation::HitsoundLibrary);
    assert_eq!(harness.state().app.document().unwrap().composer.history.position(), history);
}
