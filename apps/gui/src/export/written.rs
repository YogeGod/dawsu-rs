//! Under the difficulties in the Export window: where Export saves, what needs a look, and one
//! closed fold with every file it writes, reuses or moves out.

use super::Choices;
use super::default_copies::{self, Asked};
use dawsu_application::osz_budget::format_mb;
use dawsu_application::{Application, DefaultCopy, ExportPreview, ExportWriteMode, output::SampleNote, output::WritePlan};
use eframe::egui::{self, RichText, vec2};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The size of the map after Export, once it is known, and what osu!lazer takes.
#[derive(Clone, Copy)]
pub(super) struct Size {
    pub(super) bytes: Option<u64>,
    pub(super) limit: u64,
}

/// The folder a hitsound-only Export writes: the chosen one, else
/// `<data root>/exports/<mapset folder>-hitsound-only`, as the application's writer picks it.
pub(super) fn hitsound_only_folder(data_root: &Path, source: &Path, chosen: Option<&Path>) -> PathBuf {
    if let Some(dir) = chosen {
        return dir.to_path_buf();
    }
    let label = source.parent().and_then(Path::file_name).map_or_else(|| "mapset".into(), |n| n.to_string_lossy().into_owned());
    data_root.join("exports").join(format!("{label}-hitsound-only"))
}

/// What an Export inside a project does not do.
const IN_OSU: &str = "The map in osu! stays as it is. File > Export to osu!… writes it.";

fn small(ui: &mut egui::Ui, text: impl Into<String>, ink: egui::Color32) -> egui::Response {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(ink)).wrap_mode(egui::TextWrapMode::Wrap))
}

/// "Save as" with its three outputs. `mapset` is the name of the map's folder, `folder` is the hitsound-only folder, as it is shown, and
/// `unsaved` the open difficulty when it has changes that are not in its file. A project shows its own name: its folder is always `map`.
pub(super) fn save_as(ui: &mut egui::Ui, app: &Application, c: &mut Choices, mapset: &str, folder: &str, unsaved: Option<&str>) {
    let p = crate::theme::palette();
    ui.horizontal(|ui| {
        ui.set_min_height(32.0);
        ui.label(RichText::new("Save as").size(13.0));
        ui.add_space(8.0);
        let outputs = [
            (ExportWriteMode::Direct, ".osu files", true),
            (ExportWriteMode::Osz, ".osz file", true),
            (ExportWriteMode::HitsoundOnly, "Hitsound-only folder", true),
        ];
        crate::chrome::segmented_tabs(ui, &mut c.write_mode, &outputs);
    });
    if c.write_mode == ExportWriteMode::Direct {
        let place = match app.project_name() {
            Some(project) => format!("Writes into the difficulties in {project}. Changed files are backed up first. Save the project afterwards."),
            None => format!("Writes into the difficulties in the folder “{mapset}”. Changed files are backed up first."),
        };
        small(ui, place, p.secondary);
        if app.project_file().is_some() {
            small(ui, IN_OSU, p.secondary);
        }
        if let Some(name) = unsaved {
            small(ui, format!("[{name}] has unsaved edits. Export uses them, and does not save [{name}] itself."), p.secondary);
        }
    }
    if c.write_mode == ExportWriteMode::Osz {
        small(ui, "The whole mapset with the new hitsounds in one file. Your mapset stays as it is.", p.secondary);
        if let Some(name) = unsaved {
            small(ui, format!("[{name}] has unsaved changes. The .osz gets its last saved version, so save first."), p.warning);
        }
        if let Some(videos) = crate::to_osu::without_videos(app.left_out_videos()) {
            small(ui, videos, p.secondary);
        }
    }
    if c.write_mode == ExportWriteMode::HitsoundOnly {
        small(ui, "A folder of its own with the song, the samples and the difficulties. Your mapset stays as it is.", p.secondary);
        ui.horizontal(|ui| {
            if super::rows::small_button(ui, "Choose folder…", false, 0.0).clicked()
                && let Some(folder) = rfd::FileDialog::new().set_title("Hitsound-only folder").pick_folder()
            {
                c.hitsound_only_dir = Some(folder);
            }
            ui.add(egui::Label::new(RichText::new(folder).size(12.0).color(p.secondary)).truncate()).on_hover_text(folder);
        });
    }
}

/// One warning, its exact file and the description of the first hit, when known.
#[derive(Debug)]
pub(super) struct Warning {
    text: String,
    file: Option<String>,
    hit: Option<String>,
}

impl From<String> for Warning {
    fn from(text: String) -> Self {
        Self { text, file: None, hit: None }
    }
}

impl std::ops::Deref for Warning {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl Warning {
    fn show(&self, ui: &mut egui::Ui) {
        let line = small(ui, &self.text, crate::theme::palette().warning);
        if let Some(file) = &self.file {
            line.on_hover_text(file);
        }
    }

    fn explanation(&self) -> Option<&str> {
        self.text.strip_prefix(self.hit.as_deref()?)?.strip_prefix(": ")
    }
}

/// Preserve the first occurrence of each explanation and every affected file.
/// Untimed notes and warnings with different wording or levels stay separate.
fn show_warnings(ui: &mut egui::Ui, warnings: &[Warning]) {
    let p = crate::theme::palette();
    let mut groups = BTreeMap::new();
    for warning in warnings {
        if let Some(reason) = warning.explanation() {
            groups.entry(reason).or_insert_with(Vec::new).push(warning);
        }
    }
    for warning in warnings {
        if let Some(reason) = warning.explanation() {
            let Some(group) = groups.remove(reason) else { continue };
            if group.len() > 1 {
                small(ui, format!("{} sounds · {reason}", group.len()), p.warning);
                for member in group {
                    if let (Some(hit), Some(file)) = (&member.hit, &member.file) {
                        small(ui, hit, p.text).on_hover_text(file);
                    }
                }
                continue;
            }
        }
        warning.show(ui);
    }
}

/// Match the short name on the exported lane. Keep the full filename on hover.
fn subject(note: &SampleNote) -> String {
    let Some(first) = &note.first_use else { return note.file_name.clone() };
    let name = if note.name_is_digits {
        crate::lanes::mix_sample_name(&note.file_name).map_or_else(|| "Sound".into(), |mix| format!("{mix} · Sound"))
    } else {
        note.file_name.clone()
    };
    let more = match first.others {
        0 => String::new(),
        1 => " (+1 more hit)".into(),
        n => format!(" (+{} more hits)", crate::start::grouped(n)),
    };
    format!("{name} at {} in [{}]{more}", super::words::time(first.time), first.difficulty)
}

/// Whether the file is a default sound copy that this Export does not write.
fn stays_out(file: &str, copies: &[DefaultCopy], write: &BTreeSet<String>) -> bool {
    copies.iter().any(|copy| copy.file_name == file) && !write.contains(file)
}

/// What the mapper should know before the write: volume curves that are not used, sample files osu!
/// or the rules would trip over, and a map that gets too big.
pub(super) fn warnings(preview: Option<&ExportPreview>, size: Size) -> Vec<Warning> {
    let mut lines: Vec<Warning> = Vec::new();
    if let Some(preview) = preview {
        lines.extend(preview.plan.volume_notes.iter().cloned().map(Warning::from));
        for note in preview.plan.sample_notes().iter().filter(|note| !stays_out(&note.file_name, &preview.default_copies, &preview.write_copies)) {
            let name = subject(note);
            lines.extend(note.lines(&name).into_iter().map(|text| Warning {
                text,
                file: Some(note.file_name.clone()),
                hit: note.first_use.as_ref().map(|_| name.clone()),
            }));
        }
    }
    let near = |bytes: u64| size.limit == 0 || bytes as f64 >= size.limit as f64 * 0.85;
    if let Some(bytes) = size.bytes.filter(|bytes| near(*bytes)) {
        let (now, most) = (format_mb(bytes), format_mb(size.limit));
        lines.push(format!("The map will be {now}. osu!lazer takes {most} at most.").into());
    }
    lines
}

/// The first warning in yellow, and a link to all of them in the fold. True when that was clicked.
pub(super) fn warning_line(ui: &mut egui::Ui, warnings: &[Warning], has_fold: bool) -> bool {
    let p = crate::theme::palette();
    let Some(first) = warnings.first() else { return false };
    first.show(ui);
    warnings.len() > 1
        && has_fold
        && ui.link(RichText::new(format!("See all {} warnings", warnings.len())).size(12.0).color(p.accent_text_on(p.panel))).clicked()
}

/// The fold's title, which says when it holds a choice.
fn title(preview: &ExportPreview) -> String {
    let left_out = preview.default_copies.iter().filter(|copy| !preview.write_copies.contains(&copy.file_name)).count();
    match left_out {
        0 => "What gets written".into(),
        1 => "What gets written · 1 default sound left out".into(),
        n => format!("What gets written · {n} default sounds left out"),
    }
}

fn names<'a>(ui: &mut egui::Ui, title: &str, names: impl Iterator<Item = &'a str>) {
    let p = crate::theme::palette();
    let mut names = names.peekable();
    if names.peek().is_none() {
        return;
    }
    ui.label(RichText::new(title).size(12.0).family(crate::theme::semi_family()).color(p.secondary));
    small(ui, names.collect::<Vec<_>>().join(", "), p.text);
}

/// Everything Export writes, reuses and moves out. Answers with a choice for a default sound copy or
/// a time to go to. `reveal` opens it and brings it into view, and ends when it is open.
pub(super) fn fold(ui: &mut egui::Ui, preview: &ExportPreview, warnings: &[Warning], size: Size, backups: &str, reveal: &mut bool) -> Asked {
    let p = crate::theme::palette();
    let mut asked = Asked::default();
    if preview.plan.mix_paths().next().is_some() {
        small(ui, "Export can combine layers into a Mix or a numbered sound. Edit the individual sounds in the source difficulty.", p.secondary);
    }
    let heading = RichText::new(title(preview)).size(12.5).color(p.secondary);
    let header = egui::CollapsingHeader::new(heading).id_salt("export-what-gets-written").icon(crate::controls::fold_arrow).open(reveal.then_some(true));
    let shown = header.show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
        let plan = &preview.plan;
        if !warnings.is_empty() {
            let about = if warnings.iter().any(|warning| warning.hit.is_some()) {
                "A time is the first hit that plays the sound. Warnings without one are about a file or the whole map."
            } else {
                "They are about files or the whole map, so they have no time to go to."
            };
            small(ui, format!("Warnings ({}). {about}", warnings.len()), p.secondary);
        }
        show_warnings(ui, warnings);
        names(ui, "New sample files", plan.created_mix_paths().filter_map(file_name));
        names(ui, "Files already there that are used again", plan.reused_mix_paths().filter_map(file_name));
        moved_out(ui, preview);
        if let Some(text) = changes(plan) {
            small(ui, text, p.muted);
        }
        if preview.options.write_mode == ExportWriteMode::Direct {
            small(ui, format!("Each changed file is backed up first, in {backups}"), p.muted);
        }
        let checked = &plan.verification;
        if checked.passed && checked.checked_files > 0 {
            let difficulties = if checked.checked_files == 1 { "difficulty" } else { "difficulties" };
            let text = format!(
                "Read back and compared: {} {difficulties}, {} hits, {} sliders.",
                checked.checked_files,
                crate::start::grouped(checked.moments_checked),
                crate::start::grouped(checked.bodies_checked)
            );
            small(ui, text, p.muted);
        }
        crate::budget_bar::show_bancho_budget_bar(ui, "Size of the map", size.bytes, size.limit, None);
        asked = default_copies::section(ui, &preview.default_copies, &preview.write_copies);
    });
    if *reveal {
        shown.header_response.scroll_to_me(Some(egui::Align::TOP));
        *reveal = shown.openness < 1.0;
    }
    asked
}

fn file_name(path: &Path) -> Option<&str> {
    path.file_name()?.to_str()
}

/// "120 objects and 4 green lines change."
fn changes(plan: &WritePlan) -> Option<String> {
    let (mut objects, mut lines) = (0, 0);
    for file in &plan.files {
        let changed = file.file.change_summary();
        objects += changed.hit_objects_changed;
        lines += changed.green_lines_added + changed.green_lines_edited + changed.green_lines_removed;
    }
    let count = |n: usize, one: &str| format!("{} {one}{}", crate::start::grouped(n), if n == 1 { "" } else { "s" });
    match (objects, lines) {
        (0, 0) => None,
        (_, 0) => Some(format!("{} changed.", count(objects, "object"))),
        (0, _) => Some(format!("{} changed.", count(lines, "green line"))),
        _ => Some(format!("{} and {} changed.", count(objects, "object"), count(lines, "green line"))),
    }
}

fn moved_out(ui: &mut egui::Ui, preview: &ExportPreview) {
    let plan = &preview.stale_cleanup;
    let (old, unused) = match preview.options.write_mode {
        ExportWriteMode::Osz => ("Old dawsu! files not in the .osz", "Unused samples not in the .osz"),
        _ => ("Old dawsu! files moved out", "Unused samples moved out"),
    };
    names(ui, old, plan.stale_mixes.iter().map(String::as_str));
    names(ui, unused, plan.mapper_samples.iter().map(String::as_str));
    for line in kept_lines(plan.skipped_modified.len(), plan.skipped_retained.len()) {
        small(ui, line, crate::theme::palette().muted);
    }
}

/// The dawsu! files that stay, only when some do.
fn kept_lines(changed: usize, in_use: usize) -> Vec<String> {
    let files = |n: usize| if n == 1 { "1 old dawsu! file stays".to_string() } else { format!("{n} old dawsu! files stay") };
    let reasons = [(changed, "changed outside dawsu!"), (in_use, "still played, or needed for Undo")];
    reasons.into_iter().filter(|(count, _)| *count > 0).map(|(count, why)| format!("{}: {why}.", files(count))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_is_named_only_when_it_gets_close() {
        let mb = |mb: u64| mb * 1024 * 1024;
        let at = |bytes| warnings(None, Size { bytes, limit: mb(100) });
        assert!(at(None).is_empty() && at(Some(mb(80))).is_empty());
        let near = at(Some(mb(90)));
        assert!(near.len() == 1 && near[0].starts_with("The map will be 90") && near[0].contains("osu!lazer takes 100"), "{near:?}");
        assert_eq!(at(Some(mb(120))).len(), 1);
    }

    #[test]
    fn a_default_copy_warns_only_when_it_is_written() {
        let copy =
            DefaultCopy { file_name: "soft-hitclap3.wav".into(), sound: String::new(), reason: String::new(), left_out: String::new(), moments: Vec::new() };
        let copies = [copy];
        assert!(stays_out("soft-hitclap3.wav", &copies, &BTreeSet::new()));
        assert!(!stays_out("soft-hitclap3.wav", &copies, &BTreeSet::from(["soft-hitclap3.wav".to_owned()])));
        assert!(!stays_out("soft-hitclap4.wav", &copies, &BTreeSet::new()), "a file that is always written");
    }

    #[test]
    fn files_that_stay_have_a_reason() {
        assert!(kept_lines(0, 0).is_empty());
        assert_eq!(kept_lines(1, 2), ["1 old dawsu! file stays: changed outside dawsu!.", "2 old dawsu! files stay: still played, or needed for Undo."]);
    }

    #[test]
    fn the_hitsound_only_folder_is_in_the_data_folder_named_after_the_mapset() {
        let source = Path::new("Songs").join("1 A - B").join("x.osu");
        assert_eq!(hitsound_only_folder(Path::new("data"), &source, None), Path::new("data").join("exports").join("1 A - B-hitsound-only"));
        assert_eq!(hitsound_only_folder(Path::new("data"), &source, Some(Path::new("mine"))), Path::new("mine"));
    }
}
