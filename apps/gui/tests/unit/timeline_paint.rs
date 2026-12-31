use super::*;
use crate::wave::{WaveMipmap, column};
use egui_kittest::kittest::{NodeT, Queryable};

#[test]
fn diamond_batch_packs_four_vertices_and_six_indices_per_hit() {
    let mut batch = DiamondBatch::with_capacity(4);
    batch.push(10.0, 20.0, 8.0, 8.0, Color32::RED, Stroke::NONE);
    batch.push(30.0, 20.0, 8.0, 8.0, Color32::GREEN, Stroke::new(2.0, Color32::WHITE));
    assert_eq!(batch.fills.vertices.len(), 8);
    assert_eq!(batch.fills.indices.len(), 12);
    assert_eq!(batch.strokes.len(), 1);
}

#[test]
fn diamond_radius_and_pointer_reach_follow_lane_height() {
    for (height, radius) in [(16., 6.), (20., 8.), (21., 8.), (22., 9.), (23., 9.), (24., 10.), (40., 10.), (65., 10.)] {
        assert_eq!(hit_diamond_radius(height), radius);
        for zoom in [0.1, 1., 5., 50.] {
            assert_eq!(hit_reach_ms(height, zoom), f64::from(radius + 2.) * zoom);
        }
    }
}

#[test]
fn wave_mipmap_matches_exact_column_reduction_across_zoom_ranges() {
    let bins: Vec<WaveBin> = (0..1024)
        .map(|i| {
            let phase = i as f32 / 1024.0;
            WaveBin {
                peak: (phase * 0.9).min(1.0),
                true_peak: (phase * 0.9).min(1.0),
                amp_l: (phase * 0.85).min(1.0),
                amp_r: ((1.0 - phase) * 0.8).min(1.0),
                low: 0.2 + 0.5 * phase,
                mid: 0.3,
                high: 0.5 - 0.3 * phase,
            }
        })
        .collect();
    let mip = WaveMipmap::build(&bins);
    for (a, b) in [(0, 1), (0, 3), (3, 19), (7, 250), (0, 1024), (113, 889)] {
        let exact = column(&bins[a..b], 40.0).unwrap();
        let lod = mip.column_range(&bins, a, b, 40.0).unwrap();
        assert!((exact.peak_l - lod.peak_l).abs() < 1e-4, "peak_l mismatch on {a}..{b}");
        assert!((exact.peak_r - lod.peak_r).abs() < 1e-4, "peak_r mismatch on {a}..{b}");
        assert!((exact.rms_l - lod.rms_l).abs() < 1e-3, "rms_l mismatch on {a}..{b}");
        assert!((exact.rms_r - lod.rms_r).abs() < 1e-3, "rms_r mismatch on {a}..{b}");
        assert_eq!(exact.colour, lod.colour, "colour mismatch on {a}..{b}");
        assert_eq!(exact.clipped, lod.clipped, "clipped mismatch on {a}..{b}");
    }
}

fn loud_bins() -> Vec<WaveBin> {
    (0..400)
        .map(|i| {
            let (low, mid, high) = match (i / 100) % 3 {
                0 => (1.0, 0.2, 0.05),
                1 => (0.25, 0.9, 0.3),
                _ => (0.05, 0.2, 0.85),
            };
            let amp = if i % 100 < 50 { 0.9 } else { 0.05 };
            WaveBin { peak: amp, true_peak: amp, amp_l: amp, amp_r: amp, low, mid, high }
        })
        .collect()
}

/// Rows of the rendered image whose pixels differ from the black background.
fn painted_rows(gain: f32) -> usize {
    let _guard = crate::smoke_tests::warp_snapshot_guard();
    let bins = loud_bins();
    let mip = WaveMipmap::build(&bins);
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(400.0, 120.0)).build_ui(move |ui| {
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("wave-test")));
        let row = Rect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(400.0, 120.0));
        painter.rect_filled(row, 0.0, Color32::BLACK);
        paint_waveform_lod_gain(&painter, row, 0.0, 400.0, 0.0, 1.0, 400.0, 0.0, &bins, &mip, Color32::RED, gain);
    });
    harness.run();
    let img = harness.render().expect("wgpu render");
    (0..img.height()).filter(|&y| (0..img.width()).any(|x| img.get_pixel(x, y).0[..3] != [0, 0, 0])).count()
}

/// The real wgpu render: the waveform at 1x fills most of the row; at 0.25x it is about a
/// quarter as tall; at 8x it fills the row and stops at its edge.
#[test]
#[cfg_attr(target_os = "linux", ignore = "the Linux CI runner has no wgpu adapter; runs on Windows (WARP) and macOS")]
fn render_song_waveform_vertical_zoom_scales_the_height() {
    let full = painted_rows(1.0);
    let quarter = painted_rows(0.25);
    let eight = painted_rows(8.0);
    assert!(full >= 100, "1x covers the row: {full}");
    assert!(quarter < full / 2 && quarter > 15, "0.25x is much flatter: {quarter} vs {full}");
    assert!(eight <= 120 && eight >= full, "8x is cut at the row edge: {eight}");
}

/// The painted rows (top, bottom) of each image column, or none for an empty column.
fn column_extents(gain: f32) -> Vec<Option<(u32, u32)>> {
    let _guard = crate::smoke_tests::warp_snapshot_guard();
    let (levels, bins) = click_after_silence();
    let mip = WaveMipmap::build(&bins);
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(400.0, 120.0)).build_ui(move |ui| {
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("song-wave-test")));
        let row = Rect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(400.0, 120.0));
        painter.rect_filled(row, 0.0, Color32::BLACK);
        paint_song_wave(&painter, row, 0.0, 400.0, 0.0, 1.0, 400.0, 0.0, &bins, &mip, Some(&levels), Color32::RED, gain);
    });
    harness.run();
    let img = harness.render().expect("wgpu render");
    (0..img.width())
        .map(|x| {
            let lit: Vec<u32> = (0..img.height()).filter(|&y| img.get_pixel(x, y).0[..3] != [0, 0, 0]).collect();
            Some((*lit.first()?, *lit.last()?))
        })
        .collect()
}

/// 400 ms at 8 kHz: silence, then a loud 1 kHz tone from 200 ms.
fn click_after_silence() -> (dawsu_application::WaveLevels, Vec<WaveBin>) {
    let samples: Vec<f32> = (0..3_200).map(|i| if i < 1_600 { 0.0 } else { 0.8 * (i as f32 * std::f32::consts::TAU * 1_000.0 / 8_000.0).sin() }).collect();
    // The transient overlay needs the same attack time as the rendered levels.
    let (milliseconds, _) = samples.as_chunks::<8>();
    let bins = milliseconds
        .iter()
        .map(|ms| {
            let peak = ms.iter().map(|s| s.abs()).fold(0.0, f32::max);
            WaveBin { peak, true_peak: peak, amp_l: peak, amp_r: peak, mid: peak, ..Default::default() }
        })
        .collect();
    (dawsu_application::WaveLevels::from_samples(&samples, 1, 8_000), bins)
}

/// The real wgpu render of the Cubase-style song waveform: a flat line through the silence,
/// the attack where it really starts, and the vertical zoom scales it.
#[test]
#[cfg_attr(target_os = "linux", ignore = "the Linux CI runner has no wgpu adapter; runs on Windows (WARP) and macOS")]
fn render_song_wave_is_flat_before_the_attack_and_zooms() {
    let cols = column_extents(1.0);
    for (x, c) in cols.iter().enumerate().take(195) {
        let (top, bottom) = c.unwrap_or_else(|| panic!("column {x} has the flat line"));
        assert!(bottom - top <= 3 && (57..=63).contains(&top), "column {x} is flat: {top}..{bottom}");
    }
    for (x, c) in cols.iter().enumerate().skip(203).take(190) {
        let (top, bottom) = c.unwrap_or_else(|| panic!("column {x} is painted"));
        assert!(bottom - top >= 80, "column {x} shows the loud tone: {top}..{bottom}");
    }
    let quarter = column_extents(0.25);
    let (top, bottom) = quarter[300].expect("painted");
    assert!((20..=35).contains(&(bottom - top)), "0.25x is a quarter as tall: {top}..{bottom}");
}

/// One frame folds 1 to 4 stored columns per pixel, so even a 10-minute song zoomed all the
/// way out costs far less than a frame (criterion 4: nothing over 16 ms on the UI thread).
#[test]
fn folding_a_long_song_for_one_frame_is_fast() {
    let samples: Vec<f32> = (0..8_000 * 600).map(|i| ((i % 97) as f32 / 97.0) - 0.5).collect();
    let levels = dawsu_application::WaveLevels::from_samples(&samples, 1, 8_000);
    let started = std::time::Instant::now();
    let px = levels.pixels(0.0, 600_000.0 / 2_000.0, 2_000);
    let took = started.elapsed();
    assert!(px.iter().all(Option::is_some));
    assert!(took < std::time::Duration::from_millis(16), "a frame's fold took {took:?}");
}

/// Ctrl+Alt+wheel over the Song row steps the zoom and takes the wheel events, so the
/// timeline's own Ctrl wheel zoom does not also run; elsewhere it does nothing.
#[test]
fn ctrl_alt_wheel_over_the_song_row_steps_the_vertical_zoom() {
    struct State {
        gain: f32,
        left_over: usize,
    }
    let row = Rect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(300.0, 60.0));
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(300.0, 100.0)).build_ui_state(
        move |ui, state: &mut State| {
            if let Some(next) = take_wave_gain_wheel(ui, row, state.gain) {
                state.gain = next;
            }
            state.left_over = ui.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::MouseWheel { .. })).count());
        },
        State { gain: 1.0, left_over: 0 },
    );
    let wheel = |harness: &mut egui_kittest::Harness<'_, State>, at: Pos2, y: f32| {
        harness.event(egui::Event::PointerMoved(at));
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, y),
            modifiers: egui::Modifiers { ctrl: true, alt: true, command: true, ..Default::default() },
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        harness.step();
    };
    for _ in 0..4 {
        wheel(&mut harness, Pos2::new(100.0, 30.0), -1.0);
    }
    assert!((harness.state().gain - 0.5).abs() < 1e-3, "four notches down halve the height: {}", harness.state().gain);
    assert_eq!(harness.state().left_over, 0, "the wheel is taken");
    for _ in 0..40 {
        wheel(&mut harness, Pos2::new(100.0, 30.0), 1.0);
    }
    assert_eq!(harness.state().gain, dawsu_application::wave_gain::MAX, "clamped at 8x");
    wheel(&mut harness, Pos2::new(100.0, 90.0), -1.0);
    assert_eq!(harness.state().gain, dawsu_application::wave_gain::MAX, "outside the row the wheel is not taken");
    assert_eq!(harness.state().left_over, 1);
}

/// The control shows the legend and the zoom; - and + step it, the value resets it to 1x.
#[test]
fn the_song_row_control_shows_the_legend_and_steps_the_zoom() {
    let row = Rect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(500.0, 80.0));
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(500.0, 80.0)).build_ui_state(
        move |ui, gain: &mut f32| {
            if let Some(next) = wave_gain_control(ui, row, *gain) {
                *gain = next;
            }
        },
        2.0f32,
    );
    harness.run();
    for name in ["Kick", "Snare", "Hats"] {
        let _ = harness.get_by_label(name);
    }
    harness.get_by_label("+").click();
    harness.run();
    assert!((*harness.state() - 2.0 * dawsu_application::wave_gain::STEP).abs() < 1e-3);
    harness.get_by_label("−").click();
    harness.run();
    assert!((*harness.state() - 2.0).abs() < 1e-3);
    harness.get_by_label("2.0x").click();
    harness.run();
    assert_eq!(*harness.state(), 1.0);
    // - is off at 0.25x and + at 8x.
    for (gain, off, on) in [(dawsu_application::wave_gain::MIN, "−", "+"), (dawsu_application::wave_gain::MAX, "+", "−")] {
        *harness.state_mut() = gain;
        harness.run();
        assert!(harness.get_by_label(off).accesskit_node().is_disabled(), "{off} is off at {gain}x");
        assert!(!harness.get_by_label(on).accesskit_node().is_disabled(), "{on} is on at {gain}x");
        harness.get_by_label(off).click();
        harness.run();
        assert_eq!(*harness.state(), gain, "a click on the off {off} does nothing");
    }
}

/// The legend and zoom controls overlay the top-right of `song_row` without reducing the
/// waveform's vertical height: waveform geometry spans the entire `song_row` including behind
/// the overlay strip.
#[test]
fn legend_and_zoom_overlay_top_right_without_shrinking_song_row() {
    let bins: Vec<WaveBin> = (0..200).map(|_| WaveBin { peak: 0.95, true_peak: 0.95, amp_l: 0.95, amp_r: 0.95, low: 1.0, mid: 0.1, high: 0.05 }).collect();
    let mip = WaveMipmap::build(&bins);
    for height in [44.0_f32, 84.0, 140.0, 220.0] {
        let row = Rect::from_min_size(Pos2::new(100.0, 75.0), egui::vec2(500.0, height));
        let strip = wave_gain_strip(row).expect("overlay strip fits");
        assert!(row.contains_rect(strip), "overlay strip sits inside song_row at height {height}");
        assert!(strip.top() < row.top() + 8.0 && strip.right() <= row.right(), "overlay sits at top-right");

        let ctx = egui::Context::default();
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 400.0))), ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            let painter = ui.painter();
            paint_waveform_lod_gain(painter, row, row.left(), row.width(), 0.0, 1.0, 200.0, 0.0, &bins, &mip, Color32::RED, 1.0);
        });
        out.textures_delta.clear();
        let (mut min_y, mut max_y) = (f32::INFINITY, f32::NEG_INFINITY);
        for clipped in &out.shapes {
            if let Shape::Mesh(mesh) = &clipped.shape {
                for v in &mesh.vertices {
                    min_y = min_y.min(v.pos.y);
                    max_y = max_y.max(v.pos.y);
                }
            }
        }
        assert!(min_y < strip.bottom(), "waveform reaches behind the top overlay strip (min_y={min_y}, strip_bottom={})", strip.bottom());
        assert!(min_y >= row.top() - 0.5 && max_y <= row.bottom() + 0.5, "waveform stays inside full song_row");
        assert!((max_y - min_y) >= height * 0.9, "waveform spans full song_row height ({min_y}..{max_y} in {height})");
    }
}

#[test]
fn drum_attack_uses_the_fine_waveform_instead_of_the_coarse_bin_centre() {
    let mut samples = vec![0.; 4800];
    samples[45 * 48..60 * 48].fill(0.9);
    let levels = dawsu_application::WaveLevels::from_samples(&samples, 1, 48000);
    let mut bins = vec![dawsu_application::WaveBin::default(); 10];
    bins[4].amp_l = 1.;
    bins[4].low = 1.;
    let mut map = crate::wave::WaveMipmap::build(&bins);
    map.refine_attacks(&levels);
    let t = map.transients[0].bin as f64 * 10. + 5. + map.transients[0].correction_ms;
    assert!((t - 45.).abs() < 0.5);
    samples[45 * 48..48 * 48].fill(0.);
    let levels = dawsu_application::WaveLevels::from_samples(&samples, 1, 48000);
    map.refine_attacks(&levels);
    let t = map.transients[0].bin as f64 * 10. + 5. + map.transients[0].correction_ms;
    assert!((t - 48.).abs() < 0.5, "actual attack 48ms, coarse marker {t}");
}

/// Sharp kick attacks (both from silence and inside a loud compressed mix) render crisp
/// full-height 2 px orange transient lines strictly inside `song_row`, while a steady tone
/// renders 0 transient lines.
#[test]
fn transient_lines_render_one_orange_line_per_kick_and_stay_inside_song_row() {
    let kick = crate::wave::transient_colors()[0];
    let row = Rect::from_min_size(Pos2::new(20.0, 60.0), egui::vec2(200.0, 84.0));
    let inspect_kick_lines = |bins: &[WaveBin]| -> Vec<Rect> {
        let mip = WaveMipmap::build(bins);
        let ctx = egui::Context::default();
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 400.0))), ..Default::default() };
        let mut out = ctx.run_ui(raw, |ui| {
            let painter = ui.painter();
            paint_waveform_lod_gain(painter, row, row.left(), row.width(), 0.0, 1.0, bins.len() as f64, 0.0, bins, &mip, Color32::RED, 1.0);
        });
        out.textures_delta.clear();
        let mut rects = Vec::new();
        for clipped in &out.shapes {
            if let Shape::Mesh(mesh) = &clipped.shape {
                assert!(clipped.clip_rect.top() >= row.top() - 0.01 && clipped.clip_rect.bottom() <= row.bottom() + 0.01);
                for quad in mesh.vertices.as_chunks::<4>().0 {
                    if quad.iter().all(|v| v.color == kick) {
                        let min_x = quad.iter().map(|v| v.pos.x).fold(f32::INFINITY, f32::min);
                        let max_x = quad.iter().map(|v| v.pos.x).fold(f32::NEG_INFINITY, f32::max);
                        let min_y = quad.iter().map(|v| v.pos.y).fold(f32::INFINITY, f32::min);
                        let max_y = quad.iter().map(|v| v.pos.y).fold(f32::NEG_INFINITY, f32::max);
                        rects.push(Rect::from_min_max(Pos2::new(min_x, min_y), Pos2::new(max_x, max_y)));
                    }
                }
            }
        }
        rects
    };

    // Single sharp kick attack at column 60 with exponential decay.
    let kick_bins: Vec<WaveBin> = (0..120)
        .map(|i| {
            let amp = if i < 60 { 0.03 } else { 0.92 * 0.85_f32.powi(i - 60) };
            WaveBin { peak: amp, true_peak: amp, amp_l: amp, amp_r: amp, low: 1.0, mid: 0.1, high: 0.05 }
        })
        .collect();
    let lines = inspect_kick_lines(&kick_bins);
    assert_eq!(lines.len(), 1, "one sharp kick attack must draw exactly 1 vivid orange transient line");
    assert!((lines[0].width() - 2.0).abs() < 0.01, "transient line must be 2.0 px wide: {:?}", lines[0]);
    assert!(lines[0].top() >= row.top() && lines[0].bottom() <= row.bottom(), "transient line must stay strictly inside song_row: {:?}", lines[0]);
    assert!(lines[0].height() >= row.height() - 3.0, "transient line at 1x gain must span full song_row height: {:?}", lines[0]);

    // Loud continuous mix with two kick bursts still triggers 2 crisp orange transient lines.
    let mut loud_mix: Vec<WaveBin> =
        (0..120).map(|_| WaveBin { peak: 0.84, true_peak: 0.84, amp_l: 0.84, amp_r: 0.84, low: 0.18, mid: 0.70, high: 0.22 }).collect();
    for at in [30usize, 80usize] {
        loud_mix[at] = WaveBin { peak: 0.93, true_peak: 0.93, amp_l: 0.93, amp_r: 0.93, low: 0.78, mid: 0.68, high: 0.20 };
        loud_mix[at + 1] = WaveBin { peak: 0.88, true_peak: 0.88, amp_l: 0.88, amp_r: 0.88, low: 0.44, mid: 0.69, high: 0.21 };
    }
    let mix_lines = inspect_kick_lines(&loud_mix);
    assert_eq!(mix_lines.len(), 2, "loud mix with 2 kick bursts must draw 2 orange transient lines: {mix_lines:?}");

    // Steady tone produces 0 transient lines.
    let steady_bins = vec![WaveBin { peak: 0.8, true_peak: 0.8, amp_l: 0.8, amp_r: 0.8, low: 1.0, mid: 0.1, high: 0.05 }; 120];
    let steady_lines = inspect_kick_lines(&steady_bins);
    assert_eq!(steady_lines.len(), 0, "steady tone must draw 0 false transient lines");
}

#[test]
fn legend_solos_switch_and_reset() {
    let row = Rect::from_min_size(Pos2::ZERO, egui::vec2(500., 80.));
    let mut harness = egui_kittest::Harness::builder().with_size(row.size()).build_ui_state(
        move |ui, solo: &mut Option<usize>| {
            wave_gain_control(ui, row, 1.);
            *solo = transient_solo(ui.ctx());
        },
        None,
    );
    harness.run();
    for (name, expected) in [("Kick", Some(0)), ("Snare", Some(1)), ("Hats", Some(2)), ("Hats", None)] {
        harness.get_by_label(name).click();
        harness.run();
        assert_eq!(*harness.state(), expected);
    }
    harness.get_by_label("Kick").click();
    harness.run();
    harness.get_by_label("Snare").click_modifiers(egui::Modifiers::CTRL);
    harness.run();
    assert_eq!(*harness.state(), None, "combined bands must not solo Snare");
    harness.get_by_label("Kick").click_modifiers(egui::Modifiers::CTRL);
    harness.run();
    assert_eq!(*harness.state(), Some(1));
}

#[test]
fn legend_and_zoom_buttons_take_the_song_rows_clicks() {
    let row = Rect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(500.0, 80.0));
    let strip = wave_gain_strip(row).expect("strip");
    let buttons = wave_gain_buttons(row).expect("buttons");
    for (name, _, _, text) in legend_items(strip) {
        assert!(!buttons.intersects(text), "{name} is outside the buttons");
    }
    let probe = |at: Pos2| {
        let ctx = egui::Context::default();
        let mut over = false;
        let input = egui::RawInput { events: vec![egui::Event::PointerMoved(at)], ..Default::default() };
        ctx.run_ui(input, |ui| {
            over = over_wave_gain_control(ui, row);
        })
        .textures_delta
        .clear();
        over
    };
    assert!(probe(buttons.center()), "the buttons take the press");
    assert!(probe(legend_items(strip)[0].3.center()), "the Kick legend must not seek");
}

/// A 2 s mono 16-bit WAV of a loud 1 kHz tone at 22.05 kHz.
fn tone_wav() -> Vec<u8> {
    let (rate, frames) = (22_050u32, 44_100u32);
    let tone = |i: u32| ((i as f32 * std::f32::consts::TAU * 1_000.0 / rate as f32).sin() * 20_000.0) as i16;
    dawsu_test_support::wav16(rate, 1, &(0..frames).map(tone).collect::<Vec<i16>>())
}

/// In the whole editor: the song's levels arrive from the worker, the Song row shows the
/// legend, its + button and Ctrl+Alt+wheel set the waveform height, and neither seeks the
/// playhead nor zooms the time axis.
#[test]
fn kittest_editor_song_row_zoom_control_sets_the_height_only() {
    let _guard = crate::smoke_tests::warp_snapshot_guard();
    let scratch = dawsu_test_support::Scratch::new("song-wave-editor");
    let dir = scratch.path("map");
    std::fs::create_dir_all(&dir).expect("map folder");
    std::fs::write(dir.join("song.wav"), tone_wav()).expect("song");
    let osu = dir.join("map.osu");
    std::fs::write(&osu, "osu file format v14\n\n[General]\nAudioFilename: song.wav\nMode: 0\n\n[Metadata]\nTitle:Wave\nArtist:dawsu!\nCreator:Tests\nVersion:Normal\n\n[TimingPoints]\n0,500,4,1,0,70,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n").expect("osu");
    let mut harness = crate::smoke_tests::build_harness(&scratch);
    crate::smoke_tests::open_copied_map(&mut harness, osu);
    crate::smoke_tests::step_until(&mut harness, std::time::Duration::from_secs(20), |n| n.app.active_wave_levels().is_some());
    harness.run_steps(2);
    for name in ["Kick", "Snare", "Hats"] {
        let _ = harness.get_by_label(name);
    }
    let (position, ms_per_px) = (harness.state().app.position_ms(), harness.state().view.ms_per_px);
    let plus = harness.query_all_by_label("+").min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y)).expect("the Song row + button");
    plus.click();
    harness.run_steps(2);
    assert!((harness.state().app.wave_gain() - dawsu_application::wave_gain::STEP).abs() < 1e-3, "+ makes the waveform taller");
    assert_eq!(harness.state().app.position_ms(), position, "the + click does not seek");
    let row = harness.get_by_label("Kick").rect();
    harness.event(egui::Event::PointerMoved(Pos2::new(row.min.x - 200.0, row.center().y + 10.0)));
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, -1.0),
        modifiers: egui::Modifiers { ctrl: true, alt: true, command: true, ..Default::default() },
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
    });
    harness.run_steps(2);
    assert_eq!(harness.state().app.wave_gain(), 1.0, "one notch down goes back to 1x");
    assert_eq!(harness.state().app.position_ms(), position, "the control does not seek");
    assert_eq!(harness.state().view.ms_per_px, ms_per_px, "Ctrl+Alt+wheel does not zoom the time axis");
}
