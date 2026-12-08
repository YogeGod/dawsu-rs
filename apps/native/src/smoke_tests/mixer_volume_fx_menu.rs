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
    type_song_volume(&mut harness, "-20", egui::Key::Escape);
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
