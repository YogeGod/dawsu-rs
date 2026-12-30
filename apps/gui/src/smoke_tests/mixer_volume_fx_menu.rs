//! Headless `egui_kittest` checks for the Mixer's typeable volume and FX drop-down menu:
//! - Clicking a strip's dB readout types a volume: Enter sets it, Escape and bad text leave it,
//!   "-inf" sets the fader's minimum.
//! - Shift+click on a fader or on its dB readout resets the volume to 0 dB.
//! - A strip's FX button opens a drop-down menu under it, not the old side panel.

use super::{build_harness, copy_synthetic_multi_diff, open_copied_map, replace_focused_text};
use dawsu_test_support::Scratch;
use eframe::egui::{self, Modifiers, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn mixer_open(name: &str) -> (Scratch, Harness<'static, crate::Native>) {
    let scratch = Scratch::new(name);
    let (source, _target) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().open_mixer();
    harness.run_steps(3);
    assert!(harness.state().mixer_rect.is_some(), "the Mixer must paint");
    (scratch, harness)
}

fn song_gain(harness: &Harness<'_, crate::Native>) -> f64 {
    f64::from(harness.state().app.preferences().song_gain)
}

fn set_song_gain(harness: &mut Harness<'_, crate::Native>, gain: f32) {
    harness.state_mut().app.update_preferences(|p| p.song_gain = gain);
    harness.run_steps(2);
}

/// Clicks the Song readout, types `text` and presses `key`.
fn type_song_volume(harness: &mut Harness<'_, crate::Native>, text: &str, key: egui::Key) {
    harness.get_by_role_and_label(Role::Button, "Song volume").click();
    harness.run_steps(2);
    replace_focused_text(harness, text);
    harness.key_press(key);
    harness.run_steps(2);
}

#[test]
fn typed_db_value_sets_the_strip_volume() {
    let (_s, mut harness) = mixer_open("mixer-type-volume");
    set_song_gain(&mut harness, 1.0);
    type_song_volume(&mut harness, "-6", egui::Key::Enter);
    let want = 10f64.powf(-6.0 / 20.0);
    assert!((song_gain(&harness) - want).abs() < 1e-4, "typing -6 + Enter must set the Song volume to -6 dB, got {}", song_gain(&harness));

    // Escape leaves the volume as it was.
    harness.key_press_modifiers(Modifiers::CTRL, egui::Key::A);
    harness.run_steps(3);
    let selected = super::selection_count(harness.state());
    assert!(selected > 0);
    type_song_volume(&mut harness, "-20", egui::Key::Escape);
    assert_eq!(super::selection_count(harness.state()), selected);
    assert!((song_gain(&harness) - want).abs() < 1e-4, "Escape must cancel the typed volume");

    // Text that is no number changes nothing.
    type_song_volume(&mut harness, "too loud", egui::Key::Enter);
    assert!((song_gain(&harness) - want).abs() < 1e-4, "invalid text must be ignored");
    assert!(!harness.state().app.is_playing(), "typing a space into the volume must not start playback");

    // Above the fader's top it holds to the top (Song goes to 0 dB at most).
    type_song_volume(&mut harness, "+12 dB", egui::Key::Enter);
    assert!((song_gain(&harness) - 1.0).abs() < 1e-4, "a typed value must hold to the fader's range");

    // "-inf" is the fader's minimum (silence for Song).
    type_song_volume(&mut harness, "-inf", egui::Key::Enter);
    assert_eq!(song_gain(&harness), 0.0, "-inf must set the fader's minimum");
}

/// It stopped at 20 % (-13.98 dB) before.
#[test]
fn the_master_fader_goes_down_to_silence_and_stays_there_after_a_restart() {
    let scratch = Scratch::new("mixer-master-silence");
    let data = scratch.path("data");
    let app = dawsu_application::Application::headless_persistent(data.clone());
    assert!((app.preferences().master_gain - 0.2).abs() < 1e-6, "a new install starts at 20 %");
    let mut harness = Harness::builder().with_size(egui::vec2(1428.0, 460.0)).allow_missing_glyphs().with_context_setup(crate::theme::apply).build_ui_state(
        |ui, (app, mixer): &mut (_, crate::mixer::Mixer)| {
            crate::mixer::show(ui, app, None, &Default::default(), mixer);
        },
        (app, crate::mixer::Mixer::default()),
    );
    harness.run_steps(3);
    for (text, want) in [("-30", 10f64.powf(-30.0 / 20.0)), ("-inf", 0.0)] {
        harness.get_by_role_and_label(Role::Button, "Master volume").click();
        harness.run_steps(2);
        harness.key_press_modifiers(super::CTRL, egui::Key::A);
        harness.step();
        harness.event(egui::Event::Text(text.into()));
        harness.step();
        harness.key_press(egui::Key::Enter);
        harness.run_steps(2);
        let gain = f64::from(harness.state().0.preferences().master_gain);
        assert!((gain - want).abs() < 1e-4, "{text}: {gain}");
    }
    let restarted = dawsu_application::Application::headless_persistent(data);
    assert_eq!(restarted.preferences().master_gain, 0.0);

    // The arrow keys and Alt+wheel bring it back up from silence: -60 dB first, then step by step.
    harness.get_by_role_and_label(Role::Slider, "Master fader").hover();
    harness.run_steps(2);
    let level =
        |harness: &Harness<'_, (dawsu_application::Application, crate::mixer::Mixer)>| 20.0 * f64::from(harness.state().0.preferences().master_gain).log10();
    for want in [-60.0, -59.0, -58.0] {
        harness.key_press(egui::Key::ArrowUp);
        harness.run_steps(2);
        assert!((level(&harness) - want).abs() < 0.01, "arrow up: {} instead of {want} dB", level(&harness));
    }
    harness.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, 1.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::ALT,
        source: egui::MouseWheelSource::Unknown,
    });
    harness.run_steps(2);
    assert!((level(&harness) + 57.5).abs() < 0.01, "Alt+wheel: {} dB", level(&harness));
}

#[test]
fn shift_click_on_fader_resets_to_zero_db() {
    let (_s, mut harness) = mixer_open("mixer-shift-fader");
    set_song_gain(&mut harness, 0.25);
    harness.get_by_role_and_label(Role::Slider, "Song fader").click_modifiers(Modifiers::SHIFT);
    harness.run_steps(2);
    assert!((song_gain(&harness) - 1.0).abs() < 1e-6, "Shift+click on the Song fader must reset it to 0 dB, got {}", song_gain(&harness));
}

#[test]
fn shift_click_on_volume_readout_resets_to_zero_db() {
    let (_s, mut harness) = mixer_open("mixer-shift-readout");
    set_song_gain(&mut harness, 0.25);
    harness.get_by_role_and_label(Role::Button, "Song volume").click_modifiers(Modifiers::SHIFT);
    harness.run_steps(2);
    assert!((song_gain(&harness) - 1.0).abs() < 1e-6, "Shift+click on the Song readout must reset it to 0 dB, got {}", song_gain(&harness));
    assert!(harness.query_by_label("Song volume value").is_none(), "Shift+click must not start typing");
}

#[test]
fn fx_button_opens_a_drop_down_menu() {
    let (_s, mut harness) = mixer_open("mixer-fx-menu");
    assert!(!egui::Popup::is_any_open(&harness.ctx));
    let fx = harness.get_by_role_and_label(Role::Button, "FX inserts for Song").rect();
    harness.get_by_role_and_label(Role::Button, "FX inserts for Song").click();
    harness.run_steps(3);
    assert!(egui::Popup::is_any_open(&harness.ctx), "the FX button must open a drop-down menu");
    let add = harness.get_by_label("Add effect").rect();
    assert!(add.top() >= fx.bottom() - 1.0, "the FX menu must drop down under its button ({add:?} vs {fx:?})");
    assert!(harness.query_by_label("Undo FX").is_some() && harness.query_by_label("Redo FX").is_some(), "FX undo and redo stay reachable");

    // Escape closes the menu; the Master's FX button opens the Master's menu, a second click closes it.
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(!egui::Popup::is_any_open(&harness.ctx), "Escape must close the FX menu");
    harness.get_by_role_and_label(Role::Button, "FX inserts for Master").click();
    harness.run_steps(3);
    assert!(harness.query_by_label("Master FX").is_some(), "the Master FX button opens the Master's FX menu");
    harness.get_by_role_and_label(Role::Button, "FX inserts for Master").click();
    harness.run_steps(3);
    assert!(!egui::Popup::is_any_open(&harness.ctx), "a second click on the FX button must close its menu");
}

/// Owner bug: the Spectrum panel made the Mixer too wide, so the Master output card (Level, Peak,
/// FX) slid out of view and the Spectrum button that closes it was out of reach.
#[test]
fn spectrum_fits_a_narrow_mixer_and_its_toggle_stays_reachable() {
    for size in [egui::vec2(760.0, 640.0), egui::vec2(1600.0, 900.0)] {
        let scratch = Scratch::new("mixer-spectrum-narrow");
        let (source, _target) = copy_synthetic_multi_diff(&scratch);
        let mut harness = super::build_harness_with_size(&scratch, size);
        open_copied_map(&mut harness, source);
        harness.state_mut().open_mixer();
        harness.run_steps(3);
        if harness.state().mixer_rect.unwrap().height() < 90. {
            harness.get_by_role_and_label(Role::Tab, "Mixer").click();
            harness.run_steps(4);
        }
        let toggle = "The master output's spectrum and pitch";
        harness.get_by_role_and_label(Role::Button, toggle).click();
        harness.run_steps(4);
        assert!(harness.state().mixer.spectrum.open, "[{size:?}] the Spectrum button must open the spectrum");
        let mixer = harness.state().mixer_rect.expect("the Mixer paints");
        let visible = mixer.intersect(harness.ctx.content_rect()).expand(1.0);
        for label in ["Master output", "Level", "Peak", "Flat", "+4.5"] {
            let rect = harness.get_by_label(label).rect();
            assert!(visible.contains_rect(rect), "[{size:?}] {label} ({rect:?}) must stay inside the Mixer ({visible:?}) with the spectrum open");
        }
        for label in ["FX inserts for Master", toggle] {
            let rect = harness.get_by_role_and_label(Role::Button, label).rect();
            assert!(visible.contains_rect(rect), "[{size:?}] {label} ({rect:?}) must stay inside the Mixer ({visible:?}) with the spectrum open");
        }
        harness.get_by_role_and_label(Role::Button, toggle).click();
        harness.run_steps(3);
        assert!(!harness.state().mixer.spectrum.open, "[{size:?}] clicking the Spectrum button again must close the spectrum");
    }
}

#[test]
fn mixer_controls_fit_each_panel() {
    for (width, height) in [(601.0, 100.0), (765.0, 208.0), (765.0, 220.0), (1388.0, 160.0), (1388.0, 300.0), (1388.0, 420.0)] {
        let scratch = Scratch::new("mixer-panel");
        let app = dawsu_application::Application::headless_with_projects(scratch.path("data"));
        let size = egui::vec2(width, height);
        let mut harness =
            Harness::builder().with_size(egui::vec2(width + 40., 460.)).allow_missing_glyphs().with_context_setup(crate::theme::apply).build_ui_state(
                move |ui, (app, mixer): &mut (_, crate::mixer::Mixer)| {
                    let panel = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), if mixer.expanded { egui::vec2(width, 420.) } else { size });
                    ui.scope_builder(egui::UiBuilder::new().max_rect(panel), |ui| {
                        crate::mixer::show(ui, app, None, &Default::default(), mixer);
                    });
                },
                (app, crate::mixer::Mixer::default()),
            );
        harness.run_steps(3);
        let panel = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), size);
        for label in ["Song volume", "Master volume", "FX inserts for Master", "The master output's spectrum and pitch"] {
            let rect = harness.get_by_role_and_label(Role::Button, label).rect();
            assert!(panel.contains_rect(rect), "{label} {rect:?} outside {panel:?}");
        }

        let slider = |h: &Harness<'_, (dawsu_application::Application, crate::mixer::Mixer)>, label: &str| h.get_by_role_and_label(Role::Slider, label).rect();
        let song = slider(&harness, "Song fader");
        let master = slider(&harness, "Master fader");
        assert!(panel.contains_rect(song) && panel.contains_rect(master));
        assert!(master.left() > song.right());
        let toggle = "The master output's spectrum and pitch";
        harness.get_by_role_and_label(Role::Button, toggle).click();
        harness.run_steps(3);
        assert!(harness.state().1.spectrum.open);
        assert_eq!(slider(&harness, "Master fader"), master);
        assert!(panel.contains_rect(harness.get_by_label("Flat").rect()));
        harness.get_by_role_and_label(Role::Button, toggle).click();
        harness.run_steps(3);
        assert!(!harness.state().1.spectrum.open);
        if height == 160. || height == 300. {
            let gain = harness.state().0.preferences().song_gain;
            harness.get_by_role_and_label(Role::Button, "Expand").click();
            harness.run_steps(3);
            assert!(slider(&harness, "Song fader").height() >= song.height() + 120.);
            assert!(slider(&harness, "Master fader").height() >= master.height() + 120.);
            if height == 300. {
                assert_eq!(slider(&harness, "Song fader").height(), song.height() + 120.);
                assert_eq!(slider(&harness, "Master fader").height(), master.height() + 120.);
            }
            harness.get_by_role_and_label(Role::Button, "Collapse").click();
            harness.run_steps(3);
            assert_eq!(slider(&harness, "Song fader"), song);
            assert_eq!(slider(&harness, "Master fader"), master);
            assert_eq!(harness.state().0.preferences().song_gain, gain);
        }
        for (keys, label) in [(false, "Volume"), (true, "Velocity")] {
            harness.state_mut().1.open = true;
            harness.state_mut().1.keysounds = keys;
            harness.run_steps(2);
            harness.get_by_role_and_label(Role::Tab, label).click();
            harness.run_steps(2);
            assert!(!harness.state().1.open);
        }
    }
}

#[test]
fn mixer_lane_edit_button_opens_sample_editor() {
    let scratch = Scratch::new("mixer-edit-sample-btn");
    let (source, _target) = copy_synthetic_multi_diff(&scratch);
    let wav = dawsu_application::sample_checks::encode_pcm16_wav(&vec![0.4; 4410], 44_100, 1).unwrap();
    std::fs::write(source.parent().unwrap().join("normal-hitclap.wav"), wav).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    harness.state_mut().open_mixer();
    harness.run_steps(4);

    // Song and Hitsounds buses must not have an "Edit sample" button.
    assert!(harness.query_by_role_and_label(Role::Button, "Edit sample Song").is_none());
    assert!(harness.query_by_role_and_label(Role::Button, "Edit sample Hitsounds").is_none());

    // Find a visible lane strip's "Edit sample <name>" button and click it.
    let lane_name =
        harness.state().lanes.rows.iter().find(|r| !r.hits_ms.is_empty() && r.can_replace).map(|r| r.name.clone()).expect("visible replaceable lane with hits");
    let label = format!("Edit sample {lane_name}");
    harness.query_all_by_role_and_label(Role::Button, label.as_str()).next().expect("visible mixer lane edit sample button").click();
    super::settle_jobs(&mut harness, "open sample editor from mixer e button");
    harness.run_steps(2);
    assert!(harness.state().app.sample_editor_is_open(), "clicking 'e' on a mixer lane must open the Sample Editor");
}
