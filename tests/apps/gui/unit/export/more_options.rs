use super::*;
use eframe::egui::{accesskit::Role, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn opened(switches: CopySwitches) -> Harness<'static, CopySwitches> {
    let theme = |ctx: &egui::Context| crate::theme::apply(ctx);
    let mut harness = Harness::builder().with_size(vec2(420.0, 900.0)).with_context_setup(theme).build_ui_state(|ui, s| draw(ui, s, true), switches);
    harness.run();
    assert!(harness.query_by_label("Keep hits without a match").is_none(), "closed at first");
    harness.get_by_label(TITLE).click();
    harness.run();
    harness
}

#[test]
fn every_switch_under_more_options_changes_its_own_choice() {
    type Change = fn(&mut CopySwitches);
    let cases: [(&str, Change); 13] = [
        ("Keep hits without a match", |s| s.keep_unmatched ^= true),
        ("Copy hitsounds", |s| s.hitsounds ^= true),
        ("Copy slider body sounds", |s| s.slider_bodies ^= true),
        ("Copy sample sets and numbers", |s| s.sample_sets ^= true),
        ("Keep hits at 5%", |s| s.keep_five ^= true),
        ("Never create silent hitnormals", |s| s.never_silent ^= true),
        ("Copy storyboard samples", |s| s.storyboard ^= true),
        ("Skip samples a hit already plays", |s| s.skip_played ^= true),
        ("Skip samples at any hit", |s| s.skip_at_hits ^= true),
        (COPY_TICK_SAMPLES, |s| s.on_ticks ^= true),
        (COPY_SLIDE_SAMPLES, |s| s.on_slides ^= true),
        (COPY_MUTE_BY_DIVISOR, |s| s.mute_by_beat ^= true),
        ("Muted sample set", |s| s.muted_set = Some(SampleSet::Drum)),
    ];
    let before = CopySwitches { keep_unmatched: true, storyboard: true, mute_by_beat: true, ..CopySwitches::default() };
    for (label, change) in cases {
        let mut harness = opened(before.clone());
        if label == "Muted sample set" {
            harness.get_by_role_and_label(Role::ComboBox, label).click();
            harness.run();
            harness.get_by_role_and_label(Role::Button, "Drum").click();
        } else {
            harness.get_by_role_and_label(Role::CheckBox, label).click();
        }
        harness.run();
        let mut expected = before.clone();
        change(&mut expected);
        assert_eq!(*harness.state(), expected, "{label}");
    }
}

#[test]
fn a_list_of_beats_that_is_no_list_stays_on_screen_and_stops_the_export() {
    let mut harness = opened(CopySwitches { mute_by_beat: true, ..CopySwitches::default() });
    let field = |harness: &mut Harness<'static, CopySwitches>, text: &str| {
        harness.get_by_role_and_label(Role::TextInput, "Muted beat divisors").focus();
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness.run();
        harness.get_by_role_and_label(Role::TextInput, "Muted beat divisors").type_text(text);
        harness.run();
        harness.get_by_role_and_label(Role::TextInput, "Muted beat divisors").value()
    };
    assert_eq!(field(&mut harness, "4, x").as_deref(), Some("4, x"));
    assert!(!valid(harness.state()));
    assert_eq!(field(&mut harness, "4, 8").as_deref(), Some("4, 8"));
    assert!(valid(harness.state()));
    assert_eq!(harness.state().muted_beats, [4, 8]);
}
