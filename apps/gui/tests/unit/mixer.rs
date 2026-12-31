use super::*;
use serde_json::Value;

/// Recorded from the originals (lib/mixer.js, lib/mixerFx.js) run in Node, 2026-11-30.
fn cases() -> Value {
    serde_json::from_str(include_str!("../../src/cases/mixer.json")).unwrap()
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

/// Floats as the JS gave them, to the last place.
fn same(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= 1e-12 * a.abs().max(1.0)
}

#[test]
fn fader_and_meter_maths_match_the_js() {
    let c = cases();
    for x in c["mixerDb"].as_array().unwrap() {
        assert_eq!(db_text(f(&x[0])), x[1].as_str().unwrap(), "{x}");
    }
    for x in c["mixerFader"].as_array().unwrap() {
        assert!(same(fader_position(f(&x[0])), f(&x[1])), "{x} got {}", fader_position(f(&x[0])));
    }
    for x in c["mixerPositionGains"].as_array().unwrap() {
        let got = position_gain(f(&x[0]), f(&x[1]), f(&x[2]));
        assert!(same(got, f(&x[3])), "{x} got {got}");
    }
    for x in c["mixerMeters"].as_array().unwrap() {
        assert!(same(meter_position(f(&x[0])), f(&x[1])), "{x}");
        assert_eq!(u64::from(meter_pct(f(&x[0]))), x[2].as_u64().unwrap(), "{x}");
    }
    for x in c["mixerSteps"].as_array().unwrap() {
        let got = step_gain(f(&x[0]), f(&x[1]), f(&x[2]), f(&x[3]));
        assert!(same(got, f(&x[4])), "{x} got {got}");
    }
    for x in c["mixerReach"].as_array().unwrap() {
        let (top, bottom) = fader_reach(f(&x[0]), f(&x[1]));
        assert!(same(top, f(&x[2]["top"])) && same(bottom, f(&x[2]["bottom"])), "{x}");
    }
}

/// bottom-panel.test.mjs "arrow, Page, Home and End move a fader; other keys and modifiers go
/// to the editor", with its own values.
#[test]
fn fader_keys_move_a_fader_and_leave_the_rest_to_the_editor() {
    use egui::{Key, Modifiers};
    let key = |k: Key, m: Modifiers| fader_key(k, m, 0.5, 0.2, 1.0);
    assert_eq!(key(Key::ArrowUp, Modifiers::NONE), Some(step_gain(0.5, 1.0, 0.2, 1.0)));
    assert_eq!(key(Key::ArrowLeft, Modifiers::NONE), Some(step_gain(0.5, -1.0, 0.2, 1.0)));
    assert_eq!(key(Key::PageDown, Modifiers::NONE), Some(step_gain(0.5, -6.0, 0.2, 1.0)));
    assert_eq!(key(Key::Home, Modifiers::NONE), Some(0.2));
    assert_eq!(key(Key::End, Modifiers::NONE), Some(1.0));
    assert_eq!(key(Key::ArrowUp, Modifiers::CTRL), None);
    assert_eq!(key(Key::A, Modifiers::NONE), None);
}

#[test]
fn q_link_scaled_gain_preserves_offsets_across_clamp() {
    // Anchor starts at 1.0, peer starts at 0.5: dragging anchor to 0.0 then back to 1.0 restores 0.5.
    assert_eq!(q_link_scaled_gain(1.0, 0.0, 0.5), 0.0);
    assert_eq!(q_link_scaled_gain(1.0, 2.0, 0.5), 1.0);
    assert_eq!(q_link_scaled_gain(1.0, 1.0, 0.5), 0.5);
    // Peer clamped at 2.0 when anchor rises, then returns cleanly when anchor drops back.
    assert_eq!(q_link_scaled_gain(1.0, 1.8, 1.5), 2.0);
    assert_eq!(q_link_scaled_gain(1.0, 1.0, 1.5), 1.5);
}

#[test]
fn fx_labels_and_keys_match_the_js() {
    let c = cases();
    for x in c["fxWet"].as_array().unwrap() {
        assert_eq!(u64::from(wet_dry_percent(f(&x[0]))), x[1].as_u64().unwrap(), "{x}");
    }
    for x in c["fxLatency"].as_array().unwrap() {
        assert_eq!(latency_label(f(&x[0]), f(&x[1])), x[2].as_str().unwrap(), "{x}");
    }
    // The lane cases (song, hitsounds and master are their own keys, a strip with no lane none).
    for x in c["fxKeys"].as_array().unwrap().iter().filter(|x| x[0] == "lane" && x[1].is_object()) {
        let s = |k: &str| x[1][k].as_str().unwrap_or("").to_string();
        assert_eq!(strip_fx_key(&s("fxKey"), &s("colourKey"), &s("sourceKey")).as_deref(), x[2].as_str(), "{x}");
    }
}

#[test]
fn peak_text_shows_minus_infinity_when_silent_and_db_when_active() {
    assert_eq!(peak_text(0.0), "−∞");
    assert_eq!(peak_text(0.001), "−∞");
    assert_eq!(peak_text(-0.5), "−∞");
    assert_eq!(peak_text(f64::NAN), "−∞");
    assert_eq!(peak_text(f64::INFINITY), "−∞");
    assert_eq!(peak_text(1.0), "0.00");
    assert_eq!(peak_text(0.5), "−6.02");
    assert_eq!(peak_text(0.002), db_text(0.002));
}

#[test]
fn lane_meter_estimates_decay_from_nearby_hits() {
    let hits = [1000.0, 2000.0];
    let gains = [80, 100];
    assert_eq!(estimate_lane_peak(&hits, &gains, 999.0, 1.0, 1.0), 0.0);
    assert!((estimate_lane_peak(&hits, &gains, 1000.0, 1.0, 1.0) - 0.8).abs() < 1e-6);
    let mid = estimate_lane_peak(&hits, &gains, 1085.0, 1.0, 1.0);
    assert!(mid > 0.25 && mid < 0.35, "expected ~0.294 decay, got {mid}");
    assert_eq!(estimate_lane_peak(&hits, &gains, 1250.0, 1.0, 1.0), 0.0);
}

#[test]
fn master_limiter_ceiling_stays_below_red_clip_colour() {
    assert_eq!(meter_colour(0.25), METER_GREEN);
    assert_eq!(meter_colour(0.89), METER_HOT);
    assert_ne!(meter_colour(0.89), METER_CLIP);
    assert_eq!(meter_colour(0.98), METER_CLIP);
}

/// R-UX-COPY-POLISH-2: a strip's M, S and FX bars are 24 px click targets (they were 20 and
/// 15 px), on the shortest strip the mixer draws.
#[test]
fn strip_buttons_are_24_px_targets() {
    use egui_kittest::kittest::Queryable;
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(120.0, 200.0)).with_step_dt(1.0 / 60.0).allow_missing_glyphs().build_ui(|ui| {
        crate::theme::apply(ui.ctx());
        strip(
            ui,
            "lane",
            egui::vec2(84., 166.),
            "Kick",
            None,
            ("", ""),
            StripIcon::Hitsounds,
            None,
            (false, false, false, false, false),
            1.0,
            (0.0, 2.0),
            0.0,
            Some(&[]),
            None,
        );
    });
    harness.run();
    for label in ["Mute Kick", "Solo Kick", "FX inserts for Kick"] {
        let rect = harness.get_by_label(label).rect();
        assert!(rect.height() >= 24.0, "{label}: {rect:?} is under the 24 px target");
    }
}

/// An insert has its own button above the fader; dragging it to another strip copies it there.
#[test]
fn an_insert_button_opens_turns_off_and_copies_by_drag() {
    use egui_kittest::kittest::Queryable;
    let slot =
        |name: &str| FxSlotView { slot_id: format!("id-{name}"), plugin_path: String::new(), name: name.into(), wet_dry: 1.0, ..fx_menu::tests::slot(0) };
    let kick: Vec<FxSlotView> = ["EQ", "Reverb", "Delay", "Chorus", "Limiter"].into_iter().map(slot).collect();
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(240.0, 260.0)).with_step_dt(1.0 / 60.0).allow_missing_glyphs().build_ui_state(
        move |ui, asked: &mut Vec<(&'static str, String)>| {
            crate::theme::apply(ui.ctx());
            ui.horizontal(|ui| {
                for (name, slots) in [("Kick", &kick[..]), ("Snare", &[])] {
                    let state = (false, false, false, false, false);
                    let size = egui::vec2(99., 240.);
                    let asks = strip(ui, name, size, name, None, ("", ""), StripIcon::Hitsounds, None, state, 1.0, (0.0, 2.0), 0.0, Some(slots), None);
                    for ask in asks {
                        match ask {
                            StripAsk::OpenInsert { slot_id } => asked.push((name, format!("open {slot_id}"))),
                            StripAsk::BypassInsert { slot_id, bypassed: true } => asked.push((name, format!("off {slot_id}"))),
                            StripAsk::CopyInsert(drag) => asked.push((name, format!("copy {}", drag.slot_id))),
                            _ => {}
                        }
                    }
                }
            });
        },
        Vec::new(),
    );
    harness.run_steps(8);
    assert!(harness.query_by_label("Limiter on Kick").is_none(), "the fader keeps its room; the FX menu lists the rest");
    let eq = harness.get_by_label("EQ on Kick").rect().center();
    harness.get_by_label("EQ on Kick").click();
    harness.run_steps(8);
    harness.get_by_label("Reverb on Kick").click_secondary();
    harness.run_steps(8);
    let snare = harness.get_by_label("FX inserts for Snare").rect().center() + egui::vec2(0., 60.);
    let press = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    for events in [vec![egui::Event::PointerMoved(eq), press(eq, true)], vec![egui::Event::PointerMoved(eq + egui::vec2(20., 0.))]] {
        harness.input_mut().events.extend(events);
        harness.step();
    }
    harness.input_mut().events.push(egui::Event::PointerMoved(snare));
    harness.step();
    harness.input_mut().events.push(press(snare, false));
    harness.run_steps(8);
    let want = [("Kick", "open id-EQ".to_string()), ("Kick", "off id-Reverb".into()), ("Snare", "copy id-EQ".into())];
    assert_eq!(harness.state().as_slice(), want);
}

use crate::smoke_tests::{build_harness_with_size, copy_synthetic_multi_diff, open_copied_map};
use dawsu_test_support::Scratch;

/// A map that plays, at the moment of a hit on the active lane, with the Mixer on the screen.
fn playing_a_hit(scratch: &Scratch, size: egui::Vec2) -> egui_kittest::Harness<'static, crate::Native> {
    let (source, _) = copy_synthetic_multi_diff(scratch);
    let mut h = build_harness_with_size(scratch, size);
    open_copied_map(&mut h, source);
    h.state_mut().app.reset_fresh_open_for_tests();
    h.state_mut().open_mixer();
    h.run_steps(8);
    let row = h.state().lanes.rows.iter().find(|r| r.hits_ms.contains(&1000.0)).expect("a lane with a hit at 1000 ms").scene_row;
    let app = &mut h.state_mut().app;
    app.set_active_lane(row);
    app.seek(1000.0);
    app.set_simulated_playing_for_tests(Some(true));
    h.run_steps(3);
    h
}

/// Whether a lane's meter shows a level. Without a sound device the other meters are always empty.
fn a_meter_moves(h: &egui_kittest::Harness<'_, crate::Native>) -> bool {
    let mixer = h.state().mixer_rect.expect("the Mixer is on the screen");
    h.output().shapes.iter().any(|clipped| match &clipped.shape {
        egui::Shape::Rect(bar) => {
            let fits = mixer.contains_rect(bar.rect) && (3.0..5.0).contains(&bar.rect.height());
            fits && [METER_GREEN, METER_HOT, METER_CLIP].contains(&bar.fill)
        }
        egui::Shape::Mesh(mesh) => mesh.vertices.iter().any(|v| v.color == Color32::from_rgb(0x19, 0x97, 0x82)),
        _ => false,
    })
}

#[test]
fn lane_meters_are_empty_while_only_the_song_plays() {
    let scratch = Scratch::new("mixer-meter-song-solo");
    let mut h = playing_a_hit(&scratch, egui::vec2(1600.0, 900.0));
    assert!(a_meter_moves(&h), "the hit shows on its lane");
    h.state_mut().app.set_song_solo(true);
    h.run_steps(3);
    assert!(!a_meter_moves(&h), "the Song has solo, but a lane's meter still moves");
}

#[test]
fn a_lane_meter_stays_empty_when_the_lane_with_solo_is_hidden() {
    for size in [egui::vec2(1600.0, 900.0), egui::vec2(617.0, 948.0)] {
        let scratch = Scratch::new("mixer-meter-hidden-solo");
        let mut h = playing_a_hit(&scratch, size);
        let active = h.state().app.active_lane();
        let (mine, others): (Vec<_>, Vec<_>) = h.state().lanes.rows.iter().cloned().partition(|r| r.members.contains(&active));
        dawsu_application::presentation::mix_rows(&mut h.state_mut().app, &others[0].members, "solo");
        h.state_mut().lane_options.used = Some(mine[0].keys.clone());
        h.run_steps(3);
        assert!(h.state().lanes.rows.iter().all(|r| !r.solo), "the lane with solo is hidden");
        assert!(!a_meter_moves(&h), "{size}: the lane is silent, but its meter moves");
    }
}

#[test]
fn the_small_mixer_shows_no_level_for_a_silent_lane() {
    let scratch = Scratch::new("mixer-small-meter");
    let mut h = playing_a_hit(&scratch, egui::vec2(617.0, 948.0));
    assert!(h.state().mixer_rect.is_some_and(|r| r.height() < 90.0), "the small Mixer shows");
    assert!(a_meter_moves(&h), "the hit shows on its lane");
    let mute = |h: &mut egui_kittest::Harness<'_, crate::Native>, on: bool| {
        h.state_mut().app.update_preferences(|p| p.hitsounds_muted = on);
        h.state_mut().app.gains_changed();
        h.run_steps(3);
    };
    mute(&mut h, true);
    let while_muted = a_meter_moves(&h);
    mute(&mut h, false);
    let active = h.state().app.active_lane();
    let other = h.state().lanes.rows.iter().find(|r| !r.members.contains(&active)).expect("a second lane").members.clone();
    dawsu_application::presentation::mix_rows(&mut h.state_mut().app, &other, "solo");
    h.run_steps(3);
    assert_eq!((while_muted, a_meter_moves(&h)), (false, false), "(Hitsounds muted, another lane has solo): the lane's meter moves");
}
