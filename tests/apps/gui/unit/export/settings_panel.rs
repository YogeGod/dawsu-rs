use super::*;
use crate::hs_labels::{COPY_VOLUMES, EXPORT_MUTE_UNMATCHED, LATER_WINS, TWO_HITS};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

struct Panel {
    choices: Choices,
    silent_hitnormals: bool,
    by_drum: bool,
    flipped: Option<bool>,
}

fn panel(choices: Choices, silent_hitnormals: bool) -> Harness<'static, Panel> {
    let theme = |ctx: &egui::Context| crate::theme::apply(ctx);
    let mut harness = Harness::builder().with_size(vec2(WIDTH, 1000.0)).with_context_setup(theme).build_ui_state(
        |ui, panel: &mut Panel| {
            let flipped = draw(ui, &mut panel.choices, Some(3), panel.silent_hitnormals, panel.by_drum);
            panel.flipped = flipped.or(panel.flipped);
        },
        Panel { choices, silent_hitnormals, by_drum: false, flipped: None },
    );
    harness.run();
    harness
}

fn changed(from: &Choices, change: fn(&mut Choices)) -> Choices {
    let mut choices = from.clone();
    change(&mut choices);
    choices
}

type Change = fn(&mut Choices);

#[test]
fn every_switch_changes_its_own_choice() {
    let muted = changed(&Choices::default(), |c| c.slider_end_mute.enabled = true);
    let cases: [(&str, &Choices, Change); 11] = [
        (COPY_VOLUMES, &Choices::default(), |c| c.copy_volumes = false),
        (EXPORT_MUTE_UNMATCHED, &Choices::default(), |c| c.slider_end_mute.enabled = true),
        ("Spinner ends too", &muted, |c| c.slider_end_mute.mute_spinner_ends ^= true),
        ("Only ends without a hit", &muted, |c| c.slider_end_mute.only_unhit ^= true),
        ("Convert single sounds too", &Choices::default(), |c| c.single_format = SingleSampleFormat::MatchMixFormat),
        ("Trim and fix samples", &Choices::default(), |c| c.auto_fix_staged_mixes = true),
        ("Also use slider ticks", &Choices::default(), |c| c.tick_policy = TickPolicy::Render),
        ("Use the Shared Base volume curve", &Choices::default(), |c| c.apply_volume_envelope = false),
        ("Move old dawsu! files out", &Choices::default(), |c| c.auto_cleanup_stale = false),
        ("Move unused samples out", &Choices::default(), |c| c.take_over_samples = true),
        ("Allow new sample numbers", &Choices::default(), |c| c.allow_schema_growth = false),
    ];
    for (label, before, change) in cases {
        let mut harness = panel(before.clone(), true);
        harness.get_by_role_and_label(Role::CheckBox, label).click();
        harness.run();
        assert_eq!(harness.state().choices, changed(before, change), "{label}");
        assert_eq!(harness.state().flipped, None, "{label}");
    }
}

#[test]
fn every_list_changes_its_own_choice() {
    let muted = changed(&Choices::default(), |c| c.slider_end_mute.enabled = true);
    let cases: [(&str, &str, &Choices, Change); 5] = [
        (TWO_HITS, LATER_WINS, &Choices::default(), |c| c.later_wins = true),
        ("Sound they get", "Soft", &Choices::default(), |c| {
            c.fallback_sound = Some(FallbackSound { set: SampleSet::Soft, sound: Hitsound::Normal, volume: 80 });
        }),
        ("Ends on", "1/4 beats", &muted, |c| c.slider_end_mute.divisors = vec![4]),
        ("File type", "OGG", &Choices::default(), |c| c.mix_format = MixFormat::OggVorbis),
        ("Plays under them", "Skin, soft set", &Choices::default(), |c| c.addition_only_normal = AdditionOnlyNormal::SkinSoft),
    ];
    for (label, item, before, change) in cases {
        let mut harness = panel(before.clone(), false);
        harness.get_by_role_and_label(Role::ComboBox, label).click();
        harness.run();
        harness.get_by_role_and_label(Role::Button, item).click();
        harness.run();
        assert_eq!(harness.state().choices, changed(before, change), "{label}");
    }
}

/// It is the switch of the whole app, so the panel only asks for it.
#[test]
fn silent_hitnormals_is_asked_for_and_hides_what_plays_instead() {
    let mut harness = panel(Choices::default(), true);
    assert!(harness.query_by_label("Plays under them").is_none());
    harness.get_by_role_and_label(Role::CheckBox, "Silent hitnormals").click();
    harness.run();
    assert_eq!((harness.state().flipped, &harness.state().choices), (Some(false), &Choices::default()));
    assert!(panel(Choices::default(), false).query_by_label("Plays under them").is_some());
}

/// The hits of the other drums still have something under them, and the mapper says what.
#[test]
fn with_picked_drums_the_panel_still_asks_what_plays_under_the_others() {
    let mut harness = panel(Choices::default(), true);
    harness.state_mut().by_drum = true;
    harness.run();
    assert!(harness.query_by_label("Plays under them").is_some());
}

#[test]
fn the_mute_details_show_only_while_it_is_on() {
    assert!(panel(Choices::default(), true).query_by_label("Shortest slider").is_none());
    let harness = panel(changed(&Choices::default(), |c| c.slider_end_mute.enabled = true), true);
    for text in ["Shortest slider", "3 slider ends without a hit"] {
        assert!(harness.query_by_label(text).is_some(), "{text}");
    }
}
