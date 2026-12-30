//! The "Default sound copies" section of the Export window and the Copy hitsounds review (R-EXPORT-DEFAULT-COPIES): each file that
//! holds only osu!'s default sounds, with Write the copy or Leave it out. Leave it out is
//! the default; the rule for what players then hear is in `dawsu_application::default_copies`.

use dawsu_application::DefaultCopy;
use eframe::egui::{self, RichText};
use std::collections::BTreeSet;

/// What the section asks for: a choice for one file (`Some(name)`) or for all (`None`), and a
/// time to seek to.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Asked {
    pub(crate) choice: Option<(Option<String>, bool)>,
    pub(crate) seek: Option<f64>,
}

pub(super) const TITLE: &str = "Default sound copies";
pub(crate) const WRITE: &str = "Write the copy";
pub(super) const LEAVE: &str = "Leave it out";
pub(super) const WRITE_ALL: &str = "Write all copies";
pub(super) const LEAVE_ALL: &str = "Leave all out";

/// An osu! editor timestamp, `mm:ss:mmm`.
pub(super) fn osu_time(ms: f64) -> String {
    let ms = ms.max(0.0).round() as u64;
    format!("{:02}:{:02}:{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

/// The moment line: how many hits use the file, and the first one.
pub(super) fn moments_text(copy: &DefaultCopy) -> String {
    let count = copy.moments.len();
    let noun = if count == 1 { "hit" } else { "hits" };
    match copy.moments.first() {
        Some((difficulty, ms)) => format!("{count} {noun}, first at {} in {difficulty}", osu_time(*ms)),
        None => format!("{count} {noun}"),
    }
}

/// Write the copy / Leave it out. With a `file`, screen readers hear the file name with each
/// button ("Write the copy: soft-hitclap3.wav"); without one, the buttons are for all files
/// ("Write all copies" / "Leave all out").
fn choice_buttons(ui: &mut egui::Ui, write: Option<bool>, file: Option<&str>) -> Option<bool> {
    let mut chosen = None;
    let texts = if file.is_some() { [WRITE, LEAVE] } else { [WRITE_ALL, LEAVE_ALL] };
    for (text, value) in [(texts[0], true), (texts[1], false)] {
        let selected = write == Some(value);
        let response = ui.selectable_label(selected, text);
        if let Some(file) = file {
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, format!("{text}: {file}")));
        }
        if response.clicked() {
            chosen = Some(value);
        }
    }
    chosen
}

/// Draws the section for `copies`; `write` holds the file names chosen to be written.
pub(super) fn section(ui: &mut egui::Ui, copies: &[DefaultCopy], write: &BTreeSet<String>) -> Asked {
    section_with(ui, copies, write, "These files would hold only osu!'s default sounds. Export leaves them out unless you choose Write the copy.")
}

/// The section with its own first line (`intro`), for the Copy hitsounds and Generate review.
pub(crate) fn section_with(ui: &mut egui::Ui, copies: &[DefaultCopy], write: &BTreeSet<String>, intro: &str) -> Asked {
    let mut asked = Asked::default();
    if copies.is_empty() {
        return asked;
    }
    let p = crate::theme::palette();
    ui.label(RichText::new(TITLE).strong().size(13.0));
    ui.label(RichText::new(intro).size(12.0).color(p.secondary));
    ui.horizontal(|ui| {
        let all = if copies.iter().all(|c| write.contains(&c.file_name)) {
            Some(true)
        } else {
            copies.iter().all(|c| !write.contains(&c.file_name)).then_some(false)
        };
        if let Some(chosen) = choice_buttons(ui, all, None) {
            asked.choice = Some((None, chosen));
        }
    });
    for copy in copies {
        let written = write.contains(&copy.file_name);
        ui.separator();
        ui.label(RichText::new(&copy.file_name).strong().size(12.0)).on_hover_text(format!("Holds the default {}", copy.sound));
        ui.label(RichText::new(format!("Default {}. {}", copy.sound, copy.reason)).size(12.0));
        let moments = moments_text(copy);
        if ui.link(RichText::new(&moments).size(12.0)).on_hover_text("Go to the first hit").clicked() {
            asked.seek = copy.moments.first().map(|(_, ms)| *ms);
        }
        ui.horizontal(|ui| {
            if let Some(chosen) = choice_buttons(ui, Some(written), Some(&copy.file_name)) {
                asked.choice = Some((Some(copy.file_name.clone()), chosen));
            }
        });
        if !written {
            ui.label(RichText::new(&copy.left_out).size(12.0).color(p.secondary));
        }
    }
    asked
}

#[cfg(test)]
mod tests {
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
        use dawsu_test_support::Scratch;
        use egui_kittest::kittest::Queryable;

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
            assert!(mapset.join(&name).is_file(), "the chosen copy is written into the mapset");
            assert_eq!(harness.state().app.status(), "Exported to 1 difficulty.");
        }
    }
}
