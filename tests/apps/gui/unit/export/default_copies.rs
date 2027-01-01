use super::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

fn copy() -> DefaultCopy {
    DefaultCopy {
        file_name: "soft-hitclap3.wav".into(),
        sound: "soft clap".into(),
        reason: dawsu_application::reason_words(Some(dawsu_hitsounding::compile::MixReason::IndexesDiffer)).into(),
        left_out: "Left out: soft-hitclap3.wav is not written.".into(),
        moments: vec![("Hard".into(), 61_250.0), ("Hard".into(), 62_000.0)],
    }
}

type State = (BTreeSet<String>, Vec<Asked>);

fn harness() -> Harness<'static, State> {
    Harness::builder().with_size(egui::vec2(600.0, 400.0)).with_step_dt(1.0 / 60.0).allow_missing_glyphs().build_ui_state(
        |ui, (write, asked): &mut State| {
            let copies = [copy()];
            // The choice itself is the app's (`choose_default_copy`, see `kittest_journey`).
            let answer = section(ui, &copies, write);
            if answer != Asked::default() {
                asked.push(answer);
            }
        },
        (BTreeSet::new(), Vec::new()),
    )
}

#[test]
fn the_review_lists_each_copy_with_both_choices_and_leaves_it_out_by_default() {
    let mut harness = harness();
    harness.run();
    assert!(harness.query_by_label(TITLE).is_some());
    assert!(harness.query_by_label("soft-hitclap3.wav").is_some());
    assert!(harness.query_by_label("2 hits, first at 01:01:250 in Hard").is_some());
    assert!(harness.query_by_label_contains("different custom indexes").is_some());
    assert_eq!(harness.query_all_by_label(WRITE_ALL).count(), 1, "one for all");
    assert_eq!(harness.query_all_by_label(LEAVE_ALL).count(), 1);
    assert!(harness.query_by_label("Write the copy: soft-hitclap3.wav").is_some(), "the file's buttons name the file");
    assert!(harness.query_by_label("Leave it out: soft-hitclap3.wav").is_some());
    assert!(harness.query_by_label_contains("is not written").is_some(), "Leave it out is the default");
    assert!(harness.state().0.is_empty());

    harness.get_by_label("Write the copy: soft-hitclap3.wav").click();
    harness.run();
    assert_eq!(harness.state().1.last().unwrap().choice, Some((Some("soft-hitclap3.wav".into()), true)));
    harness.state_mut().0.insert("soft-hitclap3.wav".into());
    harness.run();
    assert!(harness.query_by_label_contains("is not written").is_none(), "a copy to write has no Left out line");

    harness.get_by_label(LEAVE_ALL).click();
    harness.run();
    assert_eq!(harness.state().1.last().unwrap().choice, Some((None, false)), "Leave all out");

    harness.get_by_label("2 hits, first at 01:01:250 in Hard").click();
    harness.run();
    assert_eq!(harness.state().1.last().unwrap().seek, Some(61_250.0));
}

/// The whole journey in the real Export window: a map with a default copy, "Write the copy:
/// <file>", Export, and the file on disk with the row that names it.
mod kittest_journey {
    use super::super::WRITE;
    use crate::export::smoke::{ONE, export, map_with_a_default_copy, open_export};
    use crate::smoke_tests::step_until;
    use dawsu_test_support::Scratch;
    use egui_kittest::kittest::Queryable;
    use std::time::Duration;

    #[test]
    fn write_the_copy_in_the_export_window_writes_the_file_and_names_it_after_export() {
        let scratch = Scratch::new("kittest-export-default-copy");
        let (mut harness, mapset, _) = map_with_a_default_copy(&scratch);

        open_export(&mut harness);
        let name = harness.state().app.export_status().preview.unwrap().default_copies[0].file_name.clone();
        assert!(!mapset.join(&name).exists());

        // The closed fold says that a sound is left out; its choices are inside.
        harness.get_by_label("What gets written · 1 default sound left out").click();
        harness.run_steps(12);
        let button = format!("{WRITE}: {name}");
        harness.get_by_label(&button).scroll_to_me();
        harness.run_steps(10);
        harness.get_by_label(&button).click();
        harness.run_steps(2);
        assert!(harness.state().app.export_status().preview.unwrap().write_copies.contains(&name), "the click chose Write the copy");

        assert!(harness.query_by_label("What gets written").is_some(), "nothing is left out any more");
        export(&mut harness, ONE);
        step_until(&mut harness, Duration::from_secs(10), |native| !native.app.is_busy() && !native.app.saves_after_export());
        assert!(mapset.join(&name).is_file(), "the chosen copy is written into the mapset");
        assert_eq!(harness.state().app.status(), "Exported to 1 difficulty. Saved [Hitsounds].");
    }
}
