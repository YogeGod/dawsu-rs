//! The Export review's "Default sound copies" section (R-EXPORT-DEFAULT-COPIES): each file that
//! holds only one of osu!'s default sounds, with Write the copy or Leave it out. Leave it out is
//! the default; the rule for what players then hear is in `dawsu_application::default_copies`.

use dawsu_application::DefaultCopy;
use eframe::egui::{self, RichText};
use std::collections::BTreeSet;

/// What the section asks for: a choice for one file (`Some(name)`) or for all (`None`), and a
/// time to seek to.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Asked {
    pub(super) choice: Option<(Option<String>, bool)>,
    pub(super) seek: Option<f64>,
}

pub(super) const TITLE: &str = "Default sound copies";
pub(super) const WRITE: &str = "Write the copy";
pub(super) const LEAVE: &str = "Leave it out";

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

/// The written-to footer line with the default copies the last write wrote, or "none".
pub(super) fn with_written(place: String, written: Option<&[String]>) -> String {
    match written {
        Some(names) if !place.is_empty() => {
            let list = if names.is_empty() { "none".to_string() } else { names.join(", ") };
            format!("{place} · Default sound copies written: {list}")
        }
        _ => place,
    }
}

/// The summary card line: how many default copies are left out and how many will be written.
pub(super) fn summary_text(copies: &[DefaultCopy], write: &BTreeSet<String>) -> Option<String> {
    let written = copies.iter().filter(|copy| write.contains(&copy.file_name)).count();
    Some(match (written, copies.len() - written) {
        (0, 0) => return None,
        (0, left) => format!("{left} left out"),
        (written, 0) => format!("{written} to write"),
        (written, left) => format!("{written} to write, {left} left out"),
    })
}

/// Write the copy / Leave it out. With a `file`, screen readers hear the file name with each
/// button ("Write the copy: soft-hitclap3.wav").
fn choice_buttons(ui: &mut egui::Ui, write: Option<bool>, file: Option<&str>) -> Option<bool> {
    let mut chosen = None;
    for (text, value) in [(WRITE, true), (LEAVE, false)] {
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
    let mut asked = Asked::default();
    if copies.is_empty() {
        return asked;
    }
    let p = crate::theme::palette();
    ui.label(RichText::new(TITLE).strong().size(13.0));
    ui.label(
        RichText::new("These files would hold only one of osu!'s default sounds. Export leaves them out unless you choose Write the copy.")
            .size(12.0)
            .color(p.secondary),
    );
    ui.horizontal(|ui| {
        ui.label(RichText::new("All:").size(12.0));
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
                let answer = section(ui, &copies, write);
                if let Some((name, chosen)) = &answer.choice {
                    let names: Vec<String> = copies.iter().map(|c| c.file_name.clone()).filter(|n| name.as_ref().is_none_or(|x| x == n)).collect();
                    for n in names {
                        if *chosen { write.insert(n) } else { write.remove(&n) };
                    }
                }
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
        assert_eq!(harness.query_all_by_label(WRITE).count(), 1, "one for all");
        assert_eq!(harness.query_all_by_label(LEAVE).count(), 1);
        assert!(harness.query_by_label("Write the copy: soft-hitclap3.wav").is_some(), "the file's buttons name the file");
        assert!(harness.query_by_label("Leave it out: soft-hitclap3.wav").is_some());
        assert!(harness.query_by_label_contains("is not written").is_some(), "Leave it out is the default");
        assert!(harness.state().0.is_empty());

        harness.get_by_label("Write the copy: soft-hitclap3.wav").click();
        harness.run();
        assert!(harness.state().0.contains("soft-hitclap3.wav"));
        assert!(harness.query_by_label_contains("is not written").is_none());

        harness.query_all_by_label(LEAVE).next().unwrap().click();
        harness.run();
        assert!(harness.state().0.is_empty(), "All: Leave it out");

        harness.get_by_label("2 hits, first at 01:01:250 in Hard").click();
        harness.run();
        assert_eq!(harness.state().1.last().unwrap().seek, Some(61_250.0));
    }

    #[test]
    fn the_write_summary_names_the_copies_written_or_none() {
        assert_eq!(with_written("Wrote to X".into(), Some(&[])), "Wrote to X · Default sound copies written: none");
        assert_eq!(with_written("Wrote to X".into(), Some(&["a.wav".into(), "b.wav".into()])), "Wrote to X · Default sound copies written: a.wav, b.wav");
        assert_eq!(with_written(String::new(), Some(&[])), "");
        assert_eq!(osu_time(61_250.0), "01:01:250");
        let copies = [copy()];
        assert_eq!(summary_text(&[], &BTreeSet::new()), None);
        assert_eq!(summary_text(&copies, &BTreeSet::new()).as_deref(), Some("1 left out"));
        assert_eq!(summary_text(&copies, &BTreeSet::from(["soft-hitclap3.wav".to_string()])).as_deref(), Some("1 to write"));
    }
}
