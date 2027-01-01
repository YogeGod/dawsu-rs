//! The Export window with "Cycle range only": what it asks for, and that the whole song comes back.

use super::smoke::{ONE, export, open_export, open_first_row, ready};
use crate::Native;
use crate::smoke_tests::{build_harness, copy_synthetic_multi_diff, open_copied_map};
use dawsu_test_support::Scratch;
use eframe::egui::{self, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use std::fs;

const CYCLE: &str = "Cycle range only";
const WHOLE: &str = "Whole song";

/// Sets the markers with the loop off, and waits until the window has seen them.
fn markers(harness: &mut Harness<'_, Native>, left: f64, right: f64) {
    harness.state_mut().app.set_locators(left, right, false);
    harness.run_steps(3);
}

fn pick(harness: &mut Harness<'_, Native>, label: &str) {
    harness.get_by_role_and_label(Role::Button, label).click();
    harness.run_steps(3);
}

fn disabled(harness: &Harness<'_, Native>, role: Role, label: &str) -> bool {
    harness.get_by_role_and_label(role, label).accesskit_node().is_disabled()
}

fn shows(harness: &Harness<'_, Native>, text: &str) -> bool {
    harness.query_all_by_label(text).next().is_some()
}

/// The choices the map keeps for the next Export and for Export at every save.
fn kept(harness: &Harness<'_, Native>) -> super::Choices {
    harness.state().app.document().unwrap().export_choices().cloned().map(super::Choices::from).unwrap()
}

/// The hit at the left marker is in, the one at the right marker is not, and the loop may be off.
#[test]
fn only_the_hits_between_the_markers_are_exported() {
    let scratch = Scratch::new("kittest-export-cycle");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let before = fs::read_to_string(&target).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    markers(&mut harness, 1500.0, 2500.0);
    ready(&mut harness, ONE);
    let whole = kept(&harness);

    pick(&mut harness, CYCLE);
    assert!(disabled(&harness, Role::Button, ONE), "the check of the whole song does not count");
    ready(&mut harness, ONE);
    for text in ["00:01.500 to 00:02.500", "from [Hitsounds] · 2 hits in the cycle range", "✓ all 2 hits"] {
        assert!(shows(&harness, text), "{text}");
    }
    let options = &harness.state().app.export_status().preview.unwrap().options;
    assert_eq!(options.copy.range, Some((1500.0, 2500.0)));
    assert!(!options.base && !options.slider_audio && !options.auto_cleanup_stale && !options.take_over_samples && !options.apply_volume_envelope);
    assert_eq!(options.tick_policy, dawsu_application::TickPolicy::Ignore);
    assert!(kept(&harness) == whole, "the map keeps the choices for the whole song");

    export(&mut harness, ONE);
    let written = fs::read_to_string(&target).unwrap();
    let objects = |text: &str| text.lines().skip_while(|line| *line != "[HitObjects]").skip(1).map(str::to_owned).collect::<Vec<_>>();
    let (old, new) = (objects(&before), objects(&written));
    assert_eq!((&new[0], &new[3]), (&old[0], &old[3]), "outside the range");
    assert!(new[1] != old[1] && new[2] != old[2], "{written}");

    open_export(&mut harness);
    assert!(!shows(&harness, "from [Hitsounds] · 2 hits in the cycle range"), "the window opens with the whole song again");
    assert_eq!(harness.state().app.export_status().preview.unwrap().options.copy.range, None);
}

/// A moved marker drops the result, a waiting Try again and Listen. The loop itself changes nothing.
#[test]
fn a_moved_marker_asks_for_a_new_check() {
    let scratch = Scratch::new("kittest-export-cycle-moved");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let before = fs::read(&target).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    markers(&mut harness, 1500.0, 2500.0);
    ready(&mut harness, ONE);
    let checked = |harness: &Harness<'_, Native>| harness.state().app.export_status().preview.map(|preview| preview.id);
    let first = checked(&harness);
    markers(&mut harness, 1400.0, 2500.0);
    ready(&mut harness, ONE);
    assert_eq!(checked(&harness), first, "the markers mean nothing to the whole song");

    pick(&mut harness, CYCLE);
    ready(&mut harness, ONE);
    let first = checked(&harness);
    harness.state_mut().app.set_cycle(true);
    harness.run_steps(3);
    assert!(!disabled(&harness, Role::Button, ONE) && checked(&harness) == first, "the loop is no part of the range");

    open_first_row(&mut harness);
    harness.get_by_label("▶ Listen").click();
    harness.run_steps(2);
    assert!(harness.state().export.listening.is_some());
    harness.state_mut().export.write_next = true;
    // Seen in the frame that would write.
    harness.state_mut().app.set_locators(900.0, 1500.0, true);
    harness.run_steps(2);
    assert!(harness.state().export.listening.is_none() && !harness.state().export.write_next);
    assert!(disabled(&harness, Role::Button, ONE));
    ready(&mut harness, ONE);
    assert!(shows(&harness, "00:00.900 to 00:01.500") && shows(&harness, "✓ 1 hit"));
    assert_eq!(harness.state().app.export_status().preview.unwrap().options.copy.range, Some((900.0, 1500.0)));
    assert!(harness.state().app.export_status().write_id.is_none());
    assert_eq!(fs::read(&target).unwrap(), before);
}

/// A range that stops being one blocks Export. It never becomes the whole song by itself.
#[test]
fn reversed_or_close_markers_cannot_be_exported() {
    let scratch = Scratch::new("kittest-export-cycle-invalid");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    for (left, right, why) in [(2500.0, 1500.0, super::section::REVERSED), (1500.0, 1505.0, super::section::SHORT)] {
        markers(&mut harness, left, right);
        assert!(disabled(&harness, Role::Button, CYCLE) && shows(&harness, why), "{why}");
        assert!(!disabled(&harness, Role::Button, ONE), "the whole song can still be exported");
        markers(&mut harness, 1500.0, 2500.0);
        pick(&mut harness, CYCLE);
        ready(&mut harness, ONE);

        markers(&mut harness, left, right);
        // Longer than the wait before a check.
        std::thread::sleep(super::CHECK_AFTER * 2);
        harness.run_steps(5);
        assert!(shows(&harness, why) && shows(&harness, "Fix the cycle range first"), "{why}");
        assert!(harness.query_by_label(ONE).is_none_or(|button| button.accesskit_node().is_disabled()));
        assert!(!shows(&harness, "✓ all 2 hits"), "no result of another range");
        pick(&mut harness, WHOLE);
        ready(&mut harness, ONE);
        assert!(shows(&harness, "✓ all 4 hits"));
    }
}

/// With every difficulty off, an `.osz` of the whole mapset is no export of a range.
#[test]
fn a_range_needs_a_difficulty_also_for_an_osz() {
    let scratch = Scratch::new("kittest-export-cycle-no-target");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    markers(&mut harness, 1500.0, 2500.0);
    harness.get_by_label(".osz file").click();
    ready(&mut harness, "Export .osz…");
    pick(&mut harness, CYCLE);
    ready(&mut harness, "Export .osz…");
    harness.get_by_label("Include Hard").click();
    harness.run_steps(3);
    assert!(disabled(&harness, Role::Button, "Export .osz…") && shows(&harness, "Switch on a difficulty first"));
    pick(&mut harness, WHOLE);
    ready(&mut harness, "Export .osz…");
}

/// The options for the whole map wait, and come back with it. What was changed for a range is not
/// kept when the window closes.
#[test]
fn the_whole_song_keeps_its_own_settings() {
    let scratch = Scratch::new("kittest-export-cycle-settings");
    let (source, _) = copy_synthetic_multi_diff(&scratch);
    // [Hitsounds] is the name of the new one.
    let own = source.with_file_name("dawsu! - Journey (Tests) [HS].osu");
    fs::write(&own, fs::read_to_string(&source).unwrap().replace("Version:Hitsounds", "Version:HS")).unwrap();
    fs::remove_file(&source).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, own);
    open_export(&mut harness);
    markers(&mut harness, 1500.0, 2500.0);
    harness.get_by_label("Include New hitsound difficulty").click();
    ready(&mut harness, "Export to 2 difficulties");
    // The range is picked before the check of this change starts: the map keeps it all the same.
    harness.state_mut().export.choices.match_within = 7.0;
    harness.step();
    pick(&mut harness, CYCLE);
    ready(&mut harness, ONE);
    assert!(shows(&harness, "only with Whole song"));
    assert!(disabled(&harness, Role::CheckBox, "Include New hitsound difficulty"));
    let before = kept(&harness);
    assert!(before.base && before.auto_cleanup_stale && before.match_within == 7.0);

    harness.get_by_label("Settings").click();
    harness.run_steps(3);
    let waiting = ["Also use slider ticks", "Use the Shared Base volume curve", "Move old dawsu! files out", "Move unused samples out", "Silent hitnormals"];
    for label in waiting {
        assert!(disabled(&harness, Role::CheckBox, label), "{label}");
    }
    harness.state_mut().export.choices.copy_volumes ^= true;
    harness.run_steps(3);
    ready(&mut harness, ONE);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state().export.open && kept(&harness) == before);

    harness.state_mut().export.open = true;
    ready(&mut harness, "Export to 2 difficulties");
    assert!(harness.state().export.choices == before && kept(&harness) == before);
    for label in waiting {
        assert!(!disabled(&harness, Role::CheckBox, label), "{label}");
    }
}

#[test]
fn permission_to_replace_hits_in_a_cycle_never_reaches_other_hits() {
    let scratch = Scratch::new("kittest-cycle-restore");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    markers(&mut harness, 1500.0, 2500.0);
    let before = harness.state().export.choices.clone();
    pick(&mut harness, CYCLE);
    let choices = &mut harness.state_mut().export.choices;
    choices.own.drop_all.insert(target.clone());
    choices.copy_volumes ^= true;
    harness.run_steps(3);
    pick(&mut harness, WHOLE);
    assert!(harness.state().export.choices == before, "the permission to replace my hits was only for the cycle");

    pick(&mut harness, CYCLE);
    harness.state_mut().export.choices.own.drop_all.insert(target);
    harness.run_steps(3);
    markers(&mut harness, 1000.0, 3000.0);
    assert!(harness.state().export.choices.own.drop_all.is_empty(), "and only for the range it was given for");
}

#[test]
fn a_pending_check_cannot_take_overwrite_permission_from_the_old_cycle_row() {
    use std::time::{Duration, Instant};

    const REPLACE: &str = "Use the export instead";
    let scratch = Scratch::new("kittest-cycle-stale-overwrite");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    export(&mut harness, ONE);
    crate::smoke_tests::step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && !n.app.export_status().cleaning_up);

    // Remove one sound inside the cycle and one outside it in the other difficulty.
    let mut changed = fs::read_to_string(&target).unwrap();
    for ms in ["1000", "2500"] {
        let hit = changed.lines().find(|line| line.split(',').nth(2) == Some(ms)).unwrap();
        let mut fields: Vec<_> = hit.split(',').collect();
        assert_ne!(fields[4], "0");
        fields[4] = "0";
        changed = changed.replace(hit, &fields.join(","));
    }
    fs::write(&target, &changed).unwrap();
    open_export(&mut harness);
    markers(&mut harness, 1000.0, 2000.0);
    pick(&mut harness, CYCLE);
    ready(&mut harness, ONE);
    open_first_row(&mut harness);
    assert!(shows(&harness, "1 change of yours stays."));
    assert!(!disabled(&harness, Role::Button, REPLACE));

    let try_old_row = |harness: &mut Harness<'_, Native>| {
        // Hold the new check until the click has passed through the window.
        harness.state_mut().export.due = Some(Instant::now() + Duration::from_secs(60));
        harness.run_steps(3);
        assert!(disabled(harness, Role::Button, ONE));
        let blocked = disabled(harness, Role::Button, REPLACE);
        pick(harness, REPLACE);
        assert!(harness.state().export.choices.own == Default::default(), "a stale click authorized an overwrite");
        assert!(blocked);
        assert!(disabled(harness, Role::Button, "Use the export at 00:01.000"));
        harness.state_mut().export.due = Some(Instant::now());
        ready(harness, ONE);
    };
    pick(&mut harness, WHOLE);
    try_old_row(&mut harness);
    assert!(shows(&harness, "2 changes of yours stay."));

    pick(&mut harness, CYCLE);
    ready(&mut harness, ONE);
    markers(&mut harness, 1000.0, 3000.0);
    try_old_row(&mut harness);
    assert!(shows(&harness, "2 changes of yours stay."));

    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(!harness.state().export.open);
    harness.state_mut().export.open = true;
    harness.step();
    try_old_row(&mut harness);
    assert!(shows(&harness, "2 changes of yours stay."));
    export(&mut harness, ONE);
    assert_eq!(fs::read_to_string(target).unwrap(), changed);
}

#[test]
fn a_difficulty_switched_off_for_a_cycle_stays_off_at_every_place() {
    let scratch = Scratch::new("kittest-export-cycle-rows");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let guest = target.with_file_name("dawsu! - Journey (Tests) [Guest].osu");
    fs::write(&guest, fs::read_to_string(&target).unwrap().replace("Version:Hard", "Version:Guest")).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    crate::smoke_tests::settle_jobs(&mut harness, "the open");
    crate::smoke_tests::click_menu_item(&mut harness, "File", "Export…");
    ready(&mut harness, "Export to 2 difficulties");
    markers(&mut harness, 1500.0, 2500.0);
    pick(&mut harness, CYCLE);
    harness.get_by_label("Include Guest").click();
    markers(&mut harness, 1500.0, 2_339.591);
    assert!(shows(&harness, "00:01.500 to 00:02.339"));
    let on = |harness: &Harness<'_, Native>| {
        ["Hard", "Guest"].map(|name| harness.get_by_label(&format!("Include {name}")).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True))
    };
    for place in [".osz file", "Hitsound-only folder", "MIDI file", "My difficulties", ".osz file", "My difficulties"] {
        harness.get_by_label(place).click();
        harness.run_steps(3);
        if place != "MIDI file" {
            assert_eq!(on(&harness), [true, false], "{place}");
        }
    }
    pick(&mut harness, WHOLE);
    assert_eq!(on(&harness), [true, true], "the whole song has its own list");
    harness.get_by_label(".osz file").click();
    harness.run_steps(3);
    assert_eq!(on(&harness), [true, true]);
}
