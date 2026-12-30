//! Which drums play alone, in Drum sound defaults: the Silent hitnormals switch of the Save menu,
//! and the drums of this difficulty it is for.

use crate::controls::Pick;
use dawsu_application::silent_rows::{SilentDrum, SilentDrums};
use dawsu_application::{Application, drum_view::DrumView};
use eframe::egui::{self, RichText};

const EVERY_HIT: &str = "All custom hits";
const PICKED: &str = "Picked drums";
const KICK_SNARE_TOMS: &str = "Kick + Snare + Toms";

/// What one frame asks for. The list is only read while it is drawn.
enum Ask {
    ByDrum(bool),
    KickSnareToms,
    Pick(Vec<String>, bool),
}

pub(super) fn show(ui: &mut egui::Ui, app: &mut Application, drums: &mut DrumView) {
    ui.spacing_mut().item_spacing.y = 4.0;
    let mut on = app.preferences().silent_hitnormals;
    if crate::chrome::switch_row(ui, &mut on, "Silent hitnormals", true).changed() {
        app.set_silent_hitnormals(on);
    }
    note(
        ui,
        if on {
            "For every map. The same switch as in the menu beside Save."
        } else {
            "Off for all maps. Your picks are saved for when you turn this back on."
        },
    );
    ui.add_space(4.0);
    let list = app.silent_drums(drums);
    let free = on && !app.is_busy();
    let asked = crate::controls::enabled_ui(ui, free, |ui| choose(ui, &list)).inner;
    let done = match asked {
        Some(Ask::ByDrum(by_drum)) => app.set_silent_by_drum(drums, by_drum),
        Some(Ask::KickSnareToms) => app.pick_silent_kick_snare_toms(drums),
        Some(Ask::Pick(ids, on)) => app.pick_silent_drums(drums, &ids, on),
        None => return,
    };
    if let Err(error) = done {
        app.set_error(Some(error));
    }
    ui.ctx().request_repaint();
}

fn note(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(11.0).color(crate::theme::palette().muted)).wrap());
}

fn choose(ui: &mut egui::Ui, list: &SilentDrums) -> Option<Ask> {
    let mut asked = None;
    ui.horizontal(|ui| {
        if list.drums.is_empty() {
            ui.disable();
        }
        let mut by_drum = list.selected;
        let choices =
            [(false, EVERY_HIT, "Custom whistles, finishes and claps play without an extra hitnormal"), (true, PICKED, "Choose drums for this difficulty")];
        if crate::controls::pick_value(ui, Pick::SMALL, &mut by_drum, &choices) {
            asked = Some(Ask::ByDrum(by_drum));
        }
        if ui
            .button(RichText::new(KICK_SNARE_TOMS).size(11.5))
            .on_hover_text("Select only kicks, snares and toms, including ghost notes. You can untick individual rows.")
            .clicked()
        {
            asked = Some(Ask::KickSnareToms);
        }
    });
    if list.drums.is_empty() {
        note(ui, "This difficulty has no drum map yet.");
        return asked;
    }
    let about = if !list.selected {
        "Custom whistles, finishes and claps play without an extra hitnormal. Choose Picked drums to select individual sounds."
    } else if list.picked_elsewhere {
        "Your picks belong to another drum map. Load it again to use them."
    } else if list.drums.iter().any(|drum| drum.on) {
        "If a selected drum plays, dawsu! silences the automatic hitnormal. A hitnormal you placed yourself always plays."
    } else {
        "Choose at least one drum to silence its automatic hitnormal."
    };
    note(ui, about);
    ui.add_space(2.0);
    egui::ScrollArea::vertical().id_salt("silent-drums").max_height(330.0).auto_shrink([false, true]).show(ui, |ui| {
        crate::controls::enabled_ui(ui, list.selected, |ui| {
            for drum in &list.drums {
                // Drums can have the same name.
                let ticked = ui.push_id(&drum.id, |ui| row(ui, drum)).inner;
                if let Some(on) = ticked {
                    asked = Some(Ask::Pick(vec![drum.id.clone()], on));
                }
            }
        });
    });
    asked
}

/// One drum. `Some` when its box was clicked.
fn row(ui: &mut egui::Ui, drum: &SilentDrum) -> Option<bool> {
    let p = crate::theme::palette();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (swatch, _) = ui.allocate_exact_size(egui::vec2(10.0, 14.0), egui::Sense::hover());
        ui.painter().rect_filled(swatch, crate::theme::RADIUS_SMALL, crate::colour::colour32(&drum.color, if ui.is_enabled() { 255 } else { 110 }));
        let mut on = drum.on;
        let ticked = ui.checkbox(&mut on, RichText::new(&drum.name).size(12.0)).changed();
        let (text, tip) = about(drum);
        ui.add(egui::Label::new(RichText::new(text).size(11.0).color(p.muted)).truncate()).on_hover_text(tip);
        ticked.then_some(on)
    })
    .inner
}

/// What stands beside a drum, and its tip.
fn about(drum: &SilentDrum) -> (String, String) {
    let Some(sound) = &drum.sound else {
        return ("no hitsound yet".into(), "It has no osu! hitsound in the drum map, so it changes nothing until it gets one.".into());
    };
    if drum.is_hitnormal {
        return (format!("{sound}, always heard"), "It is a hitnormal itself, so osu! has nothing to add under it.".into());
    }
    if drum.shares_with.is_empty() {
        return (sound.clone(), format!("Plays {sound}"));
    }
    let others = drum.shares_with.join(", ");
    (format!("{sound}, with {others}"), format!("The same sound as {others}. They are on or off together."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::drum_view::DrumMapAction;
    use dawsu_test_support::Scratch;
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    type Panel = Harness<'static, (Application, DrumView)>;

    #[test]
    fn choices_without_a_kit_cannot_trigger_a_missing_map_error() {
        let h = Harness::builder().with_context_setup(crate::theme::apply).build_ui(|ui| {
            choose(ui, &SilentDrums::default());
        });
        for label in [PICKED, KICK_SNARE_TOMS] {
            assert!(h.get_by_label(label).accesskit_node().is_disabled(), "{label}");
        }
    }

    /// The list for a difficulty with the built-in osu! kit, whose Soft Snare (row 3) has no
    /// hitsound and whose Whistle (row 10) is on the lane of Drum Tom.
    fn panel(name: &str) -> (Scratch, Panel) {
        let scratch = Scratch::new(name);
        let map = crate::smoke_tests::copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Silent (Tests) [Test].osu");
        let mut app = Application::headless_with_projects(scratch.path("data"));
        crate::smoke_tests::open_without_window(&mut app, map);
        let mut drums = DrumView::for_editor();
        let path = app.document().unwrap().path.clone();
        drums.sync_on_document_open(&mut app);
        drums.ensure_initialized(&mut app, &path).unwrap();
        let tom = drums.build_view(&app, false).unwrap().drum_view.rows[5].lane_key.clone();
        assert!(tom.is_some());
        let lanes = vec![(3, None), (10, tom)];
        drums.apply_action_and_sync(&mut app, &path, DrumMapAction::AssignRows { lanes }).unwrap();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(430.0, 560.0))
            .with_context_setup(crate::theme::apply)
            .build_ui_state(|ui, (app, drums): &mut (Application, DrumView)| show(ui, app, drums), (app, drums));
        harness.run_steps(3);
        (scratch, harness)
    }

    fn click(h: &mut Panel, label: &str) {
        h.get_by_label(label).click();
        h.run_steps(3);
        assert_eq!(h.state().0.error(), None);
    }

    fn is_ticked(h: &Panel, name: &str) -> bool {
        h.get_by_role_and_label(Role::CheckBox, name).accesskit_node().toggled() == Some(Toggled::True)
    }

    fn tick(h: &mut Panel, name: &str) {
        h.get_by_role_and_label(Role::CheckBox, name).click();
        h.run_steps(3);
        assert_eq!(h.state().0.error(), None);
    }

    fn picked(h: &Panel) -> Vec<String> {
        let (app, drums) = h.state();
        app.silent_drums(drums).drums.iter().filter(|drum| drum.on).map(|drum| drum.name.clone()).collect()
    }

    #[test]
    fn the_drums_stand_in_the_order_of_the_drum_map_and_say_what_they_play() {
        let (_scratch, mut h) = panel("silent-tab-list");
        let (app, drums) = h.state();
        let names: Vec<String> = app.silent_drums(drums).drums.iter().map(|drum| drum.name.clone()).collect();
        let rows: Vec<String> = drums.build_view(app, false).unwrap().drum_view.rows.iter().map(|row| row.name.clone()).collect();
        assert_eq!(names, rows);
        assert!(!app.silent_drums(drums).selected, "looking changes nothing");
        let mut top = 0.0;
        for name in &names {
            let at = h.get_by_role_and_label(Role::CheckBox, name).rect().top();
            assert!(at > top, "{name}");
            top = at;
        }
        click(&mut h, PICKED);
        assert!(h.query_by_label("no hitsound yet").is_some());
        assert!(h.query_all_by_label_contains("always heard").count() >= 1);
        assert!(h.query_by_label_contains("with Whistle").is_some());
    }

    #[test]
    fn picking_a_drum_ticks_what_shares_its_sound_and_every_hit_keeps_the_ticks() {
        let (_scratch, mut h) = panel("silent-tab-pick");
        click(&mut h, PICKED);
        assert!(picked(&h).is_empty());
        tick(&mut h, "Whistle");
        assert!(is_ticked(&h, "Whistle") && is_ticked(&h, "Drum Tom (Clap)"));
        assert!(h.state().0.is_dirty());
        click(&mut h, EVERY_HIT);
        let (app, drums) = h.state();
        assert!(!app.silent_drums(drums).selected && !app.is_dirty());
        click(&mut h, PICKED);
        assert_eq!(picked(&h), ["Drum Tom (Clap)", "Whistle"]);
        tick(&mut h, "Drum Tom (Clap)");
        assert!(picked(&h).is_empty());
    }

    #[test]
    fn one_click_takes_kick_snare_and_toms_and_each_can_go_again() {
        let (_scratch, mut h) = panel("silent-tab-body");
        click(&mut h, KICK_SNARE_TOMS);
        assert!(h.state().0.silent_drums(&h.state().1).selected);
        for name in ["Drum Kick", "Soft Snare (Clap)", "Drum Tom (Clap)", "Floor Tom (Finish)"] {
            assert!(is_ticked(&h, name), "{name}");
        }
        assert!(!is_ticked(&h, "Cymbal Finish"));
        tick(&mut h, "Floor Tom (Finish)");
        assert!(!is_ticked(&h, "Floor Tom (Finish)") && is_ticked(&h, "Drum Kick"));
    }

    #[test]
    fn the_switch_is_the_one_of_the_save_menu_and_keeps_the_ticks() {
        let (_scratch, mut h) = panel("silent-tab-switch");
        click(&mut h, KICK_SNARE_TOMS);
        let before = picked(&h);
        click(&mut h, "Silent hitnormals");
        assert!(!h.state().0.preferences().silent_hitnormals);
        h.get_by_role_and_label(Role::CheckBox, "Drum Kick").click();
        h.run_steps(3);
        assert_eq!(picked(&h), before, "nothing to pick while it is off");
        click(&mut h, "Silent hitnormals");
        assert!(h.state().0.preferences().silent_hitnormals);
        assert_eq!(picked(&h), before);
    }
}
