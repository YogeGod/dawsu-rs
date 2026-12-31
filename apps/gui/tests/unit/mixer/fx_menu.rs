use super::*;
use dawsu_application::{AbBank, AvailableEffectView, FxSlotView};
use egui_kittest::kittest::Queryable;

pub(crate) fn slot(i: usize) -> FxSlotView {
    FxSlotView {
        slot_id: format!("slot-{i}"),
        plugin_path: format!("C:/VST3/Fx{i}.vst3"),
        plugin_uid: None,
        name: format!("Effect {i}"),
        bypassed: i % 2 == 1,
        wet_dry: 0.5,
        active_bank: AbBank::A,
        has_state_a: false,
        has_state_b: false,
        pinned: false,
        editor_open: false,
        alive: true,
        available: true,
        latency_samples: 0,
        late_blocks: 0,
        unavailable_reason: None,
    }
}

fn menu_harness(slots: usize, scratch: &dawsu_test_support::Scratch) -> egui_kittest::Harness<'static, (Application, Mixer)> {
    let app = Application::headless_with_projects(scratch.path("data"));
    let mut snapshot = app.mixer_fx_snapshot();
    snapshot.strips.insert("song".into(), (0..slots).map(slot).collect());
    snapshot.available_effects = (0..60)
        .map(|i| AvailableEffectView {
            name: format!("Plugin {i}"),
            vendor: "Vendor".into(),
            uid: None,
            path: format!("C:/VST3/P{i}.vst3").into(),
            category: "Fx".into(),
        })
        .collect();
    let mixer = Mixer { fx: Some(snapshot), ..Mixer::default() };
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(800.0, 600.0)).with_step_dt(1.0 / 60.0).allow_missing_glyphs().build_ui_state(
        |ui, (app, mixer): &mut (Application, Mixer)| {
            crate::theme::apply(ui.ctx());
            let button = ui.button("FX inserts for Song");
            show(&button, app, mixer, "song", "Song");
        },
        (app, mixer),
    );
    harness.run();
    harness.get_by_label("FX inserts for Song").click();
    harness.run();
    harness
}

/// A full strip (8 inserts): every insert action is in the menu, and the menu stays on the
/// screen (the inserts scroll).
#[test]
fn a_full_strip_keeps_every_fx_action_in_a_menu_on_screen() {
    let scratch = dawsu_test_support::Scratch::new("fx-menu-full");
    let harness = menu_harness(MAX_INSERTS, &scratch);
    let screen = harness.ctx.content_rect().expand(1.0);
    for label in ["Song FX", "On", "Off", "↑", "↓", "×", "A", "A→B", "UI", "Pin", "Add effect", "Undo FX", "Redo FX"] {
        let rect = harness.query_all_by_label(label).next().unwrap_or_else(|| panic!("{label} must be in the FX menu")).rect();
        assert!(screen.contains_rect(rect), "{label} ({rect:?}) must be on the screen");
    }
    assert!(harness.query_all_by_label("Effect 0").next().is_some(), "the first insert is listed");
}

/// Off, UI and Pin look like buttons while they are off, also in this menu.
#[test]
fn the_buttons_that_are_off_keep_their_border() {
    let scratch = dawsu_test_support::Scratch::new("fx-menu-off");
    let harness = menu_harness(2, &scratch);
    for name in ["Off", "UI", "Pin"] {
        let at = harness.query_all_by_label(name).next().unwrap().rect();
        let border = harness.output().shapes.iter().any(|clipped| match &clipped.shape {
            egui::Shape::Rect(r) => {
                at.expand(1.5).contains_rect(r.rect) && r.rect.expand(1.5).contains_rect(at) && r.stroke.width > 0.0 && r.stroke.color.a() > 0
            }
            _ => false,
        });
        assert!(border, "{name} has a border");
    }
}

/// Add effect lists every scanned effect in a list that scrolls on the screen.
#[test]
fn add_effect_lists_the_scanned_effects_on_screen() {
    let scratch = dawsu_test_support::Scratch::new("fx-menu-add");
    let mut harness = menu_harness(1, &scratch);
    harness.get_by_label("Add effect").click();
    harness.run();
    let screen = harness.ctx.content_rect().expand(1.0);
    let first = harness.get_by_label("Plugin 0 — Vendor").rect();
    assert!(screen.contains_rect(first), "the first effect ({first:?}) must be on the screen");
    let second = harness.get_by_label("Plugin 1 — Vendor").rect();
    assert!(screen.contains_rect(second), "the effect list ({second:?}) must open on the screen");
}
