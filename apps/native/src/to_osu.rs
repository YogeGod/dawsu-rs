//! File > Export… while a project is open: the window that lists what goes into the map in osu!,
//! and File > Save project as…. The check and the write are in `dawsu-application`.

use crate::Native;
use dawsu_application::project_file::to_osu::{Plan, Row, State};
use dawsu_application::{Application, ToOsu};
use eframe::egui::{self, Align, Layout, RichText};
use std::path::{Path, PathBuf};

const WIDTH: f32 = 620.0;
/// More names than this end in "and 12 more".
const NAMES: usize = 8;

impl Native {
    /// Export… goes to osu! while a project is open. Else it copies to the other difficulties.
    pub(crate) fn open_export(&mut self) {
        if self.app.project_file().is_some() {
            self.app.open_to_osu();
        } else {
            self.export.open = true;
        }
    }

    pub(crate) fn pick_and_save_project(&mut self) {
        let name =
            self.app.project_name().or_else(|| Some(Path::new(&self.app.suggested_osz_filename()?).with_extension("dawsuhs").to_string_lossy().into_owned()));
        if let Some(target) = pick_project_file(&name.unwrap_or_else(|| "project.dawsuhs".into())) {
            self.app.save_project_as(target);
        }
    }

    pub(crate) fn show_to_osu(&mut self, ctx: &egui::Context) {
        if show(ctx, &mut self.app) {
            self.app.close_to_osu();
            self.export_osz.open(&mut self.app);
        }
    }
}

#[cfg(test)]
thread_local! {
    /// What the next file or folder window answers in a test.
    pub(crate) static PICK_FOR_TEST: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn pick_project_file(suggested: &str) -> Option<PathBuf> {
    #[cfg(test)]
    {
        assert!(suggested.ends_with(".dawsuhs"), "{suggested}");
        PICK_FOR_TEST.with(|pick| pick.borrow_mut().take())
    }
    #[cfg(not(test))]
    rfd::FileDialog::new().set_title("Save project as").add_filter("dawsu! project", &["dawsuhs"]).set_file_name(suggested).save_file()
}

fn pick_folder() -> Option<PathBuf> {
    #[cfg(test)]
    {
        PICK_FOR_TEST.with(|pick| pick.borrow_mut().take())
    }
    #[cfg(not(test))]
    rfd::FileDialog::new().set_title("The map's folder in osu!").pick_folder()
}

/// What the mapper does in one frame.
#[derive(Default)]
struct Asked {
    folder: bool,
    choose: Option<(String, bool)>,
    replace: Option<bool>,
    save: bool,
    export: bool,
    again: bool,
    osz: bool,
}

/// Draws the window while it is open. Answers whether the mapper wants an `.osz` instead.
fn show(ctx: &egui::Context, app: &mut Application) -> bool {
    let Some(window) = app.to_osu() else { return false };
    let (mut open, mut asked) = (true, Asked::default());
    crate::chrome::modal_frame(ctx, crate::chrome::ModalSpec::new("export-to-osu", "Export to osu!", WIDTH), &mut open, |m| {
        m.header(|ui| {
            let name = app.project_name().unwrap_or_default();
            ui.add(egui::Label::new(RichText::new(name).size(13.0).color(crate::theme::palette().muted)).truncate());
        });
        m.body(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            body(ui, app, window, &mut asked);
        });
        let mut close = false;
        m.footer(|ui| close = footer(ui, app, window, &mut asked));
        if close {
            m.close();
        }
    });
    if window.is_checking() || window.is_writing() {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
    if asked.folder
        && let Some(folder) = pick_folder()
    {
        app.set_to_osu_folder(&folder);
    }
    if let Some((difficulty, on)) = asked.choose {
        app.choose_for_osu(&difficulty, on);
    }
    if let Some(on) = asked.replace {
        app.replace_sounds_in_osu(on);
    }
    if asked.again {
        app.check_to_osu_again();
    }
    if asked.save {
        app.save();
    }
    if asked.export {
        app.export_to_osu();
    }
    if !open {
        app.close_to_osu();
    }
    asked.osz
}

fn body(ui: &mut egui::Ui, app: &Application, window: &ToOsu, asked: &mut Asked) {
    let p = crate::theme::palette();
    let idle = !window.is_writing() && !app.is_busy();
    match window.folder() {
        Some(folder) => {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    asked.folder = crate::chrome::secondary_button(ui, "Change…", idle).clicked();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(crate::prompts::display_path(&folder.to_string_lossy())).size(12.5).color(p.secondary)).truncate(),
                        );
                    });
                });
            });
        }
        None => {
            ui.label("dawsu! does not know where this map is in osu!. Choose its folder in osu!'s Songs folder.");
            ui.label("Is the map not in osu! yet? Then export an .osz and open that in osu!.");
            asked.folder = crate::chrome::secondary_button(ui, "Choose folder…", idle).clicked();
        }
    }
    if let Some(done) = window.done() {
        ui.label(RichText::new(done).color(p.teal));
    }
    if let Some(error) = window.error() {
        ui.label(RichText::new(error).color(p.error));
    }
    if window.is_writing() {
        spinner(ui, "Exporting…");
    } else if app.is_dirty() {
        ui.label("The project has unsaved changes. Save it first, then dawsu! shows what goes into osu!.");
    } else if window.is_checking() {
        spinner(ui, "Comparing with osu!…");
    } else if let Some(plan) = window.plan() {
        difficulties(ui, plan, idle, asked);
        sounds(ui, plan, idle, asked);
    }
}

fn spinner(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(text);
    });
}

fn difficulties(ui: &mut egui::Ui, plan: &Plan, idle: bool, asked: &mut Asked) {
    let p = crate::theme::palette();
    ui.label(RichText::new("Difficulties").font(crate::theme::semibold(13.0)));
    egui::Frame::new().fill(p.panel).stroke(egui::Stroke::new(1.0, p.border)).corner_radius(crate::theme::RADIUS_PANEL).inner_margin(8).show(ui, |ui| {
        egui::ScrollArea::vertical().id_salt("to-osu-difficulties").max_height(240.0).auto_shrink([false, true]).show(ui, |ui| {
            for row in &plan.difficulties {
                ui.horizontal(|ui| {
                    let mut on = row.chosen;
                    let can = idle && row.state != State::OnlyInOsu && row.problem.is_none();
                    if ui.add_enabled(can, egui::Checkbox::new(&mut on, &row.name)).changed() {
                        asked.choose = Some((row.file.clone(), on));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(what_happens(row)).size(12.0).color(if row.problem.is_some() { p.error } else { p.muted }));
                    });
                });
            }
        });
    });
}

/// What the Export does to one difficulty.
fn what_happens(row: &Row) -> String {
    if let Some(problem) = &row.problem {
        return problem.clone();
    }
    let hits = |n: usize| if n == 1 { "1 hit".to_owned() } else { format!("{n} hits") };
    let mut parts = vec![
        match (row.state, row.chosen, row.changes) {
            (State::OnlyInOsu, ..) => "Only in osu!, stays as it is",
            (State::Missing, true, _) => "Will be added",
            (State::Missing, false, _) => "Not in osu!",
            (_, false, _) => "Stays as it is",
            (State::Changed, true, false) => "Changed in osu!, has these hitsounds already",
            (State::Same, true, false) => "osu! has it already",
            (State::Same, true, true) => "Will be replaced",
            (State::Changed, true, true) => "Changed in osu!, gets only the hitsounds",
        }
        .to_owned(),
    ];
    if row.no_object > 0 {
        parts.push(format!("{} without an object there", hits(row.no_object)));
    }
    if row.left_out > 0 {
        parts.push(format!("{} not fitting there", hits(row.left_out)));
    }
    parts.join(" · ")
}

fn sounds(ui: &mut egui::Ui, plan: &Plan, idle: bool, asked: &mut Asked) {
    let p = crate::theme::palette();
    let mut line = |title: &str, names: &[String], color| {
        if !names.is_empty() {
            ui.label(RichText::new(format!("{title}: {}", some_of(names))).size(12.5).color(color));
        }
    };
    line("New sounds", &plan.added, p.secondary);
    line("Replaced sounds", &plan.replaced, p.secondary);
    line("These sounds are different in osu!, and not from this project", &plan.conflicts, p.warning);
    if !plan.conflicts.is_empty() {
        let mut on = !plan.blocked();
        if ui.add_enabled(idle, egui::Checkbox::new(&mut on, "Replace them with the project's sounds. dawsu! keeps a backup.")).changed() {
            asked.replace = Some(on);
        }
    }
    let mut line = |title: &str, names: &[String], color| {
        if !names.is_empty() {
            ui.label(RichText::new(format!("{title}: {}", some_of(names))).size(12.5).color(color));
        }
    };
    line("These sounds play in osu! but are not in the project. Delete them there if you do not want them", &plan.still_play, p.warning);
    line("Not in the project any more, still in osu!", &plan.leftovers, p.muted);
}

fn some_of(names: &[String]) -> String {
    match names.len().checked_sub(NAMES) {
        Some(more) if more > 0 => format!("{} and {more} more", names[..NAMES].join(", ")),
        _ => names.join(", "),
    }
}

/// Answers whether to close the window.
fn footer(ui: &mut egui::Ui, app: &Application, window: &ToOsu, asked: &mut Asked) -> bool {
    let idle = !window.is_writing() && !app.is_busy();
    asked.osz = crate::chrome::secondary_button(ui, "Export .osz…", idle).clicked();
    let mut close = false;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if app.is_dirty() {
            asked.save = crate::chrome::primary_button(ui, "Save", idle).clicked();
        } else if window.error().is_some() && window.plan().is_none() && window.folder().is_some() {
            asked.again = crate::chrome::primary_button(ui, "Check again", idle && !window.is_checking()).clicked();
        } else {
            asked.export = crate::chrome::primary_button(ui, "Export to osu!", app.can_export_to_osu()).clicked();
        }
        close = crate::chrome::secondary_button(ui, "Close", !window.is_writing()).clicked();
    });
    close
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_says_what_happens_and_what_is_lost() {
        let row =
            |state, chosen, changes| Row { file: "hard.osu".into(), name: "Hard".into(), state, chosen, changes, no_object: 0, left_out: 0, problem: None };
        assert_eq!(what_happens(&row(State::Same, true, false)), "osu! has it already");
        assert_eq!(what_happens(&row(State::Missing, false, false)), "Not in osu!");
        let changed = Row { no_object: 1, left_out: 2, ..row(State::Changed, true, true) };
        assert_eq!(what_happens(&changed), "Changed in osu!, gets only the hitsounds · 1 hit without an object there · 2 hits not fitting there");
        assert_eq!(what_happens(&Row { problem: Some("No.".into()), ..row(State::Changed, false, false) }), "No.");
    }

    #[test]
    fn a_long_list_of_names_is_cut() {
        let names: Vec<String> = (1..=10).map(|n| n.to_string()).collect();
        assert_eq!(some_of(&names), "1, 2, 3, 4, 5, 6, 7, 8 and 2 more");
        assert_eq!(some_of(&names[..8]), "1, 2, 3, 4, 5, 6, 7, 8");
    }
}
