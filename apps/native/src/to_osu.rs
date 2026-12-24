//! File > Export… while a project is open: the window that lists what goes into the map in osu!,
//! and File > Save project as…. The check and the write are in `dawsu-application`.

use crate::Native;
use crate::export::{rows, words::Tone};
use dawsu_application::project_file::to_osu::{Plan, Row, State, hits_that_stay};
use dawsu_application::{Application, ToOsu};
use eframe::egui::{self, Align, Color32, Layout, RichText, Sense, UiBuilder, vec2};
use std::path::{Path, PathBuf};

/// As wide as the Export window.
const WIDTH: f32 = 760.0;
const LIST_H: f32 = 400.0;
/// The switch under the list, and the space above it.
const AGREE_H: f32 = 28.0;
/// More names than this end in "and 12 more".
const NAMES: usize = 8;
pub(crate) const AGREE: &str = "Export these sounds anyway. dawsu! keeps a backup of every sound it replaces.";
pub(crate) const USE_PROJECT: &str = "Use the project's instead";
const KEEP_THEM: &str = "Keep them";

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
    /// The project replaces the hits that changed in osu!, or they stay.
    replace: Option<(String, bool)>,
    agree: Option<bool>,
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
    if let Some((difficulty, on)) = asked.replace {
        app.replace_in_osu(&difficulty, on);
    }
    if let Some(on) = asked.agree {
        app.agree_in_osu(on);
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
        Some(folder) => asked.folder = folder_row(ui, folder, idle),
        None => {
            ui.label("dawsu! does not know where this map is in osu!. Choose its folder in osu!'s Songs folder.");
            ui.label("Is the map not in osu! yet? Then export an .osz and open that in osu!.");
            asked.folder = crate::controls::enabled_ui(ui, idle, |ui| rows::small_button(ui, "Choose folder…", false, 0.0)).inner.clicked();
        }
    }
    for (text, ink) in [(window.done(), p.play), (window.error(), p.error)] {
        if let Some(text) = text {
            note(ui, ink, text);
        }
    }
    let busy = if window.is_writing() { Some("Exporting…") } else { window.is_checking().then_some("Checking…") };
    if app.is_dirty() && !window.is_writing() {
        ui.label("The project has unsaved changes. Save it first, then dawsu! shows what goes into osu!.");
    } else if let Some(folder) = window.folder().filter(|_| busy.is_some() || window.plan().is_some()) {
        list(ui, folder, window.plan(), busy, idle, asked);
    }
    if let Some(videos) = without_videos(app.left_out_videos()) {
        small(ui, videos, p.muted);
    }
}

/// Where the map is in osu!. Answers whether the mapper wants another folder.
fn folder_row(ui: &mut egui::Ui, folder: &Path, idle: bool) -> bool {
    let p = crate::theme::palette();
    ui.horizontal(|ui| {
        ui.set_min_height(26.0);
        ui.label(RichText::new("Folder in osu!").size(13.0));
        ui.add_space(8.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let clicked = crate::controls::enabled_ui(ui, idle, |ui| rows::small_button(ui, "Change…", false, 0.0)).inner.clicked();
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let folder = crate::prompts::display_path(&folder.to_string_lossy());
                ui.add(egui::Label::new(RichText::new(&folder).size(12.0).color(p.secondary)).truncate()).on_hover_text(folder);
            });
            clicked
        })
        .inner
    })
    .inner
}

/// The difficulties and the sounds, always at the same height, so the window does not move under the
/// pointer. A switch starts a new check: until that is done, the difficulties of the last one stay.
fn list(ui: &mut egui::Ui, folder: &Path, plan: Option<&Plan>, busy: Option<&str>, idle: bool, asked: &mut Asked) {
    let p = crate::theme::palette();
    let last = egui::Id::unique("to-osu-difficulties").with(folder);
    let mut difficulties: Vec<Row> = match plan {
        Some(plan) => plan.difficulties.clone(),
        None => ui.data(|data| data.get_temp(last)).unwrap_or_default(),
    };
    let to_agree = plan.is_some_and(|plan| !plan.to_agree().is_empty());
    let height = ui.available_height().min(LIST_H) - if to_agree { AGREE_H } else { 0.0 };
    egui::ScrollArea::vertical().id_salt("to-osu-list").max_height(height).auto_shrink(false).show(ui, |ui| {
        if plan.is_some_and(|plan| plan.unknown_map) {
            note(ui, p.warning, "This looks like another map: no difficulty here has a file name from the project. If it is the right map, switch them on.");
        }
        ui.label(RichText::new("Export to").size(12.5).family(crate::theme::semi_family()).color(p.secondary));
        if let Some(busy) = busy.filter(|_| difficulties.is_empty()) {
            small(ui, busy, p.muted);
        }
        for row in &mut difficulties {
            match difficulty(ui, row, busy, idle) {
                Some(Click::Switch) => {
                    row.chosen = !row.chosen;
                    asked.choose = Some((row.file.clone(), row.chosen));
                }
                Some(Click::Replace(on)) => asked.replace = Some((row.file.clone(), on)),
                None => {}
            }
        }
        if let Some(plan) = plan {
            sound_lists(ui, plan);
        }
    });
    ui.data_mut(|data| data.insert_temp(last, difficulties));
    if let Some(plan) = plan.filter(|_| to_agree) {
        let mut on = !plan.blocked();
        if crate::chrome::switch_row(ui, &mut on, AGREE, idle).changed() {
            asked.agree = Some(on);
        }
    }
}

fn small(ui: &mut egui::Ui, text: impl Into<String>, ink: Color32) {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(ink)).wrap());
}

/// Something to look at, in a tinted band.
fn note(ui: &mut egui::Ui, ink: Color32, text: &str) {
    rows::bar(ui, ink, |ui| _ = ui.add(egui::Label::new(RichText::new(text).size(12.5)).wrap()));
}

/// What an `.osz` of the project lacks, said before the mapper exports one.
fn without_videos(videos: &[String]) -> Option<String> {
    (!videos.is_empty()).then(|| format!("A project has no video, so an .osz of it does not have {}.", some_of(videos)))
}

enum Click {
    Switch,
    /// Whether the project replaces the hits that changed in osu!.
    Replace(bool),
}

/// One card, as in the Export window.
fn difficulty(ui: &mut egui::Ui, row: &Row, busy: Option<&str>, idle: bool) -> Option<Click> {
    let p = crate::theme::palette();
    let can_switch = row.state != State::OnlyInOsu && row.problem.is_none();
    let status = match busy {
        Some(busy) if row.chosen => (Tone::Quiet, busy.to_owned()),
        _ => what_happens(row),
    };
    let edge = if row.problem.is_some() { p.error } else { p.border };
    let mut clicked = None;
    ui.push_id(&row.file, |ui| {
        rows::card(row.chosen, edge).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), rows::HEAD_H), Sense::hover());
            let head = UiBuilder::new().max_rect(rect.shrink2(vec2(12.0, 0.0))).layout(Layout::left_to_right(Align::Center));
            if rows::switch_name_status(&mut ui.new_child(head), &row.name, &row.file, row.chosen, can_switch && idle, vec![status]) {
                clicked = Some(Click::Switch);
            }
            let lines = match &row.problem {
                Some(problem) => vec![(Tone::Error, problem.clone())],
                None => theirs(row).into_iter().chain(details(row).map(|text| (Tone::Warning, text))).collect(),
            };
            if busy.is_none() && !lines.is_empty() {
                // Under the name.
                egui::Frame::NONE.inner_margin(egui::Margin { left: 52, right: 12, top: 0, bottom: 12 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for (tone, text) in lines {
                        small(ui, text, tone.ink());
                    }
                    if let Some((label, on)) = button(row)
                        && crate::controls::enabled_ui(ui, idle, |ui| rows::small_button(ui, label, false, 0.0)).inner.clicked()
                    {
                        clicked = Some(Click::Replace(on));
                    }
                });
            }
        });
    });
    clicked
}

/// Whether hits or timed samples that changed in osu! stay as they are there.
fn keeps_changes(row: &Row) -> bool {
    row.kept + row.timed_deleted > 0
}

/// What the Export does to one difficulty.
fn what_happens(row: &Row) -> (Tone, String) {
    let (tone, text) = match (row.state, row.chosen, row.changes) {
        (State::OnlyInOsu, ..) => (Tone::Quiet, "only in osu!, stays as it is"),
        (State::Missing, true, _) => (Tone::Good, "will be added"),
        (State::Missing, false, _) => (Tone::Quiet, "not in osu!"),
        (State::Changed, false, _) if row.unsure => (Tone::Warning, "changed in osu!, stays as it is"),
        (_, false, _) => (Tone::Quiet, "stays as it is"),
        (State::Changed, true, false) if keeps_changes(row) => (Tone::Quiet, "hitsounds changed in osu!, stays as it is"),
        (State::Changed, true, true) if keeps_changes(row) => (Tone::Good, "changed in osu!, gets the other hitsounds"),
        (State::Changed, true, false) => (Tone::Quiet, "changed in osu!, has these hitsounds already"),
        (State::Same, true, false) => (Tone::Quiet, "osu! has it already"),
        (State::Same, true, true) => (Tone::Good, "will be replaced"),
        (State::Changed, true, true) => (Tone::Good, "changed in osu!, gets only the hitsounds"),
    };
    (tone, text.to_owned())
}

/// What happens to the hitsounds that changed in osu!.
fn theirs(row: &Row) -> Option<(Tone, String)> {
    let (tone, text) = match (row.unsure, row.chosen) {
        (true, false) => (Tone::Warning, "dawsu! cannot tell which hitsounds in osu! are newer. Switch this on to use the project's.".into()),
        (true, true) => (Tone::Warning, "Its hitsounds in osu! will be replaced. dawsu! keeps a backup.".into()),
        (false, true) if row.replaced => (Tone::Warning, "The hitsounds changed in osu! will be replaced. dawsu! keeps a backup.".into()),
        (false, true) if row.kept > 0 => (Tone::Quiet, hits_that_stay(row.kept)),
        _ => return None,
    };
    Some((tone, text))
}

/// The button under these lines, and whether the project's hitsounds come after a click.
fn button(row: &Row) -> Option<(&'static str, bool)> {
    match (row.chosen, row.replaced) {
        (true, true) => Some((KEEP_THEM, false)),
        (true, false) if keeps_changes(row) => Some((USE_PROJECT, true)),
        _ => None,
    }
}

/// Where osu! will not have the same hitsounds as the project.
fn details(row: &Row) -> Option<String> {
    let count = |n: usize, one: &str, more: &str| (n > 0).then(|| if n == 1 { format!("1 {one}") } else { format!("{n} {more}") });
    let parts: Vec<String> = [
        count(row.no_object, "hit without an object there", "hits without an object there"),
        count(row.left_out, "hit not fitting there", "hits not fitting there"),
        count(row.timed_in_osu, "timed sample that is only in osu! stays", "timed samples that are only in osu! stay"),
        count(row.timed_deleted, "timed sample that is gone in osu! stays away", "timed samples that are gone in osu! stay away"),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn sound_lists(ui: &mut egui::Ui, plan: &Plan) {
    let p = crate::theme::palette();
    // The mapper agrees to the first two, so every name is there.
    let mut warnings = vec![("These sounds are different in osu!, and not from this project".to_owned(), plan.conflicts.join(", "))];
    for other in &plan.affected {
        warnings.push((format!("{} stays as it is, but these sounds change in it", other.difficulty), other.sounds.join(", ")));
    }
    let still_play = "These sounds play in osu! but are not in the project. Delete them there if you do not want them";
    warnings.push((still_play.to_owned(), some_of(&plan.still_play)));
    for (title, names) in warnings.iter().filter(|(_, names)| !names.is_empty()) {
        note(ui, p.warning, &format!("{title}: {names}"));
    }
    for (title, names, ink) in [
        ("New sounds", &plan.added, p.secondary),
        ("Replaced sounds", &plan.replaced, p.secondary),
        ("Not in the project any more, still in osu!", &plan.leftovers, p.muted),
    ] {
        if !names.is_empty() {
            small(ui, format!("{title}: {}", some_of(names)), ink);
        }
    }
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
        let row = |state, chosen, changes| Row { chosen, changes, ..Row::new("hard.osu".into(), "Hard".into(), state) };
        let says = |row: &Row| what_happens(row).1;
        assert_eq!(says(&row(State::Same, true, false)), "osu! has it already");
        assert_eq!(says(&row(State::Missing, false, false)), "not in osu!");
        assert_eq!(details(&row(State::Same, true, true)), None);
        let changed = Row { no_object: 1, left_out: 2, timed_in_osu: 1, timed_deleted: 1, ..row(State::Changed, true, true) };
        assert_eq!(what_happens(&changed), (Tone::Good, "changed in osu!, gets the other hitsounds".into()));
        let all = "1 hit without an object there · 2 hits not fitting there · 1 timed sample that is only in osu! stays · 1 timed sample that is gone in osu! stays away";
        assert_eq!(details(&changed).as_deref(), Some(all));
        assert_eq!(says(&row(State::Changed, false, false)), "stays as it is");
    }

    #[test]
    fn a_row_says_which_side_wins() {
        let row = |chosen, changes| Row { chosen, changes, ..Row::new("hard.osu".into(), "Hard".into(), State::Changed) };
        let says = |row: &Row| (what_happens(row).1, theirs(row).map(|(_, text)| text), button(row).map(|(label, _)| label));
        let line = |text: &str| Some(text.to_owned());
        assert_eq!(says(&row(true, true)), ("changed in osu!, gets only the hitsounds".into(), None, None));
        let both = Row { kept: 12, ..row(true, true) };
        assert_eq!(says(&both), ("changed in osu!, gets the other hitsounds".into(), line("12 hits changed in osu! stay."), Some("Use the project's instead")));
        let only_osu = Row { kept: 1, ..row(true, false) };
        assert_eq!(
            says(&only_osu),
            ("hitsounds changed in osu!, stays as it is".into(), line("1 hit changed in osu! stays."), Some("Use the project's instead"))
        );
        let timed = Row { timed_deleted: 1, ..row(true, false) };
        assert_eq!(says(&timed), ("hitsounds changed in osu!, stays as it is".into(), None, Some("Use the project's instead")));
        let replaced = Row { replaced: true, ..row(true, true) };
        let lost = "The hitsounds changed in osu! will be replaced. dawsu! keeps a backup.";
        assert_eq!(says(&replaced), ("changed in osu!, gets only the hitsounds".into(), line(lost), Some("Keep them")));
        assert_eq!(says(&Row { replaced: true, ..row(false, false) }), ("stays as it is".into(), None, None));

        let unsure = |chosen| Row { unsure: true, ..row(chosen, chosen) };
        assert_eq!(what_happens(&unsure(false)).0, Tone::Warning);
        let cannot_tell = "dawsu! cannot tell which hitsounds in osu! are newer. Switch this on to use the project's.";
        assert_eq!(says(&unsure(false)), ("changed in osu!, stays as it is".into(), line(cannot_tell), None));
        let lost = "Its hitsounds in osu! will be replaced. dawsu! keeps a backup.";
        assert_eq!(says(&unsure(true)), ("changed in osu!, gets only the hitsounds".into(), line(lost), None));
    }

    #[test]
    fn an_osz_without_its_video_is_no_surprise() {
        assert_eq!(without_videos(&[]), None);
        assert_eq!(without_videos(&["video.mp4".into()]).as_deref(), Some("A project has no video, so an .osz of it does not have video.mp4."));
    }

    #[test]
    fn a_long_list_of_names_is_cut() {
        let names: Vec<String> = (1..=10).map(|n| n.to_string()).collect();
        assert_eq!(some_of(&names), "1, 2, 3, 4, 5, 6, 7, 8 and 2 more");
        assert_eq!(some_of(&names[..8]), "1, 2, 3, 4, 5, 6, 7, 8");
    }
}
