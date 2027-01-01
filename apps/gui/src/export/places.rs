//! Where to: the four places on top of the Export window, and the line above the button that says
//! what it writes there. The place is the window's own. Only My difficulties reads and keeps the
//! map's list of difficulties that are switched off: an `.osz` and a folder work theirs out.

use super::{Export, Key, difficulty_name, name_of, rows, written};
use crate::controls::{Choice, Pick};
use crate::toasts;
use dawsu_application::{Application, ExportPreview, ExportWriteMode};
use eframe::egui::{self, Color32, RichText};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Difficulties,
    Osz,
    Folder,
    Midi,
}

/// Each place with its name and its icon.
const PLACES: [(Place, &str, &str); 4] = [
    (Place::Difficulties, "My difficulties", "AudioWaveform"),
    (Place::Osz, ".osz file", "Package"),
    (Place::Folder, "Hitsound-only folder", "Folder"),
    (Place::Midi, "MIDI file", "Music"),
];

/// The button for a MIDI file, which opens the Save dialog first.
pub(super) const EXPORT_MIDI: &str = "Export MIDI…";
/// What an Export inside a project does not do.
const IN_OSU: &str = "The map in osu! stays as it is. File > Export to osu!… writes it.";
/// More names than this end in "and 2 more".
const NAMES: usize = 5;

impl Export {
    pub(crate) fn open_at(&mut self, place: Place) {
        (self.open, self.asked_for) = (true, Some(place));
    }

    pub(crate) fn place(&self) -> Place {
        match self.choices.write_mode {
            _ if self.midi => Place::Midi,
            ExportWriteMode::Direct => Place::Difficulties,
            ExportWriteMode::Osz => Place::Osz,
            ExportWriteMode::HitsoundOnly => Place::Folder,
        }
    }

    /// Goes to `place`, with the rows that belong there: also on opening, when it is the one from before.
    pub(super) fn go(&mut self, app: &mut Application, place: Place, targets: &[PathBuf]) {
        self.keep_choices(app, targets);
        // The choices of the whole song, also while only the cycle range is picked.
        let song = self.whole.as_ref().unwrap_or(&self.choices);
        if song.write_mode == ExportWriteMode::Direct {
            self.mine = (song.left_out.clone(), song.base);
            self.mine_in_cycle = self.whole.is_some().then(|| self.choices.left_out.clone());
        }
        self.midi = place == Place::Midi;
        // Every place starts its own check, also when nothing else is different.
        self.wanted = None;
        self.finds_rows = false;
        let mode = match place {
            Place::Midi => return self.stop_listening(app),
            Place::Difficulties => {
                self.set_rows(self.mine.1, <[String]>::to_vec);
                ExportWriteMode::Direct
            }
            Place::Osz | Place::Folder => {
                // [Hitsounds] is for all of them. Another difficulty only for those it was exported to before.
                let for_all = app.document().is_some_and(|document| document.hs_mode);
                if !for_all {
                    self.finds_rows = true;
                    app.read_export_records();
                }
                self.start_rows(targets, |_| for_all);
                if place == Place::Osz { ExportWriteMode::Osz } else { ExportWriteMode::HitsoundOnly }
            }
        };
        for choices in std::iter::once(&mut self.choices).chain(&mut self.whole) {
            choices.write_mode = mode;
        }
    }

    /// `off` makes the list of a place from the one of My difficulties. The cycle range has its own.
    fn set_rows(&mut self, base: bool, off: impl Fn(&[String]) -> Vec<String>) {
        let song = off(&self.mine.0);
        let cycle = self.mine_in_cycle.as_deref().map(&off);
        if let Some(whole) = &mut self.whole {
            (whole.left_out, whole.base) = (song.clone(), base);
        }
        (self.choices.left_out, self.choices.base) = (cycle.unwrap_or(song), base);
    }

    /// The rows of an `.osz` or a folder: those that `gets` the hits. One that is off under My difficulties
    /// or new in the folder starts without it: a guest's difficulty gets no new sounds in a file that is
    /// uploaded.
    fn start_rows(&mut self, targets: &[PathBuf], gets: impl Fn(&Path) -> bool) {
        let new = self.seen.1.clone();
        let is_off = |mine: &[String], name: &String| mine.contains(name) || new.contains(name);
        self.set_rows(false, |mine| {
            targets.iter().map(|target| (target, name_of(target))).filter(|(target, name)| !gets(target) || is_off(mine, name)).map(|(_, name)| name).collect()
        });
    }

    /// Switches on the difficulties that got the hits of this one before, once that is known.
    pub(super) fn follow_records(&mut self, app: &Application, targets: &[PathBuf]) {
        if self.finds_rows && app.has_export_records() {
            self.finds_rows = false;
            self.start_rows(targets, |target| app.was_exported_from_here(target));
        }
    }

    /// Notices a difficulty that appears in the folder while the window is open. `opens`: it opens now.
    pub(super) fn follow_folder(&mut self, targets: &[PathBuf], opens: bool) {
        if opens {
            self.seen = Default::default();
        }
        let new: Vec<_> = targets.iter().map(|target| name_of(target)).filter(|name| !self.seen.0.contains(name)).collect();
        self.seen.0.extend(new.iter().cloned());
        if opens || new.is_empty() {
            return;
        }
        for choices in std::iter::once(&mut self.choices).chain(&mut self.whole).filter(|choices| choices.write_mode != ExportWriteMode::Direct) {
            choices.left_out.extend(new.iter().cloned());
        }
        self.seen.1.extend(new);
    }

    /// Asks where the `.osz` goes. False when the mapper cancelled.
    pub(super) fn pick_osz(&mut self, app: &Application) -> bool {
        let suggested = app.suggested_osz_filename().unwrap_or_else(|| "beatmap.osz".into());
        self.osz_target = crate::prompts::pick_export_osz_file(&suggested);
        self.osz_target.is_some()
    }

    /// Every difficulty is off: packs the mapset as it is saved. The message comes when it is done.
    pub(super) fn pack_saved_map(&mut self, app: &mut Application) {
        if let Some(target) = self.osz_target.take() {
            self.stop_listening(app);
            app.request_export_osz(target);
            self.open = false;
        }
    }

    /// Asks where the MIDI file goes and writes it. The window stays open when nothing was written.
    pub(super) fn write_midi(&mut self, app: &Application) {
        let name = self.for_map.as_deref().and_then(Path::file_stem).map_or_else(|| "hitsounds".into(), |stem| stem.to_string_lossy());
        let Some(path) = crate::prompts::pick_export_midi_file(&format!("{name}.mid")) else { return };
        let (tone, title, body) = match app.export_midi(&path) {
            Ok(count) => {
                self.open = false;
                ("success", "MIDI exported", format!("{count} notes written to {}.", name_of(&path)))
            }
            Err(error) => ("error", "Export MIDI failed", error),
        };
        toasts::show(toasts::Input { tone, title: title.into(), body, ..Default::default() });
    }
}

/// The places in one row. Answers with another one when it was clicked.
pub(super) fn draw(ui: &mut egui::Ui, at: Place) -> Option<Place> {
    let p = crate::theme::palette();
    ui.label(RichText::new("Where to").size(12.5).family(crate::theme::semi_family()).color(p.secondary));
    let choices = PLACES.map(|(place, label, icon)| Choice::new(place, label, place == at).icon(crate::chrome::icon(ui.ctx(), icon).map(|icon| icon.id())));
    let width = ui.available_width();
    Pick::ROW.width(width).show(ui, &choices).filter(|place| *place != at)
}

/// "Easy, Hard and Insane".
fn listed(names: &[String]) -> String {
    let (shown, more) = names.split_at(names.len().min(NAMES));
    let mut shown: Vec<_> = shown.iter().map(String::as_str).collect();
    let more = if more.is_empty() { None } else { Some(format!("{} more", more.len())) };
    shown.extend(more.as_deref());
    match shown.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => shown.concat(),
    }
}

fn line(ui: &mut egui::Ui, text: impl Into<String>, ink: Color32) {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(ink)).wrap_mode(egui::TextWrapMode::Wrap));
}

/// What the button writes, and what the mapper has to know or pick for it. Answers with a click on Save now.
pub(super) fn says(ui: &mut egui::Ui, app: &Application, export: &mut Export, key: &Key, preview: Option<&ExportPreview>) -> bool {
    let p = crate::theme::palette();
    let open = difficulty_name(&key.source);
    let is_skipped = |path: &Path| preview.is_some_and(|preview| preview.plan.skipped.iter().any(|skip| skip.path == path));
    let mut names: Vec<_> = key.targets.iter().filter(|path| !is_skipped(path)).map(|path| difficulty_name(path)).collect();
    let no_new = preview.is_some_and(|preview| preview.plan.skipped.iter().any(|skip| skip.new_difficulty));
    if key.choices.base && !key.choices.cycle && !no_new {
        names.push("a new hitsound difficulty".into());
    }
    let (on, names) = (!names.is_empty(), listed(&names));
    match export.place() {
        Place::Difficulties => match app.project_name() {
            Some(project) => {
                let text = format!("Writes into the difficulties in {project}. Changed files are backed up first. Then the project is saved.");
                line(ui, text, p.secondary);
                line(ui, IN_OSU, p.secondary);
            }
            None if !on => line(ui, "Every difficulty is switched off.", p.secondary),
            None if app.is_dirty() => line(ui, format!("Writes {names}, then saves [{open}]. Changed files are backed up first."), p.secondary),
            None => line(ui, format!("Writes {names}. Changed files are backed up first."), p.secondary),
        },
        Place::Osz => {
            let text = if on {
                format!("Puts the whole mapset into one .osz file, with these hits in {names}. Your mapset stays as it is.")
            } else {
                "Puts the mapset as it is saved into one .osz file.".into()
            };
            line(ui, text, p.secondary);
            if let Some(videos) = crate::to_osu::without_videos(app.left_out_videos()) {
                line(ui, videos, p.secondary);
            }
            return app.is_dirty() && save_first(ui, app, &open);
        }
        Place::Folder => {
            let text = if on {
                format!("Writes {names} with the song and the sounds into a folder of its own. Your mapset stays as it is.")
            } else {
                "Every difficulty is switched off. Your mapset stays as it is.".into()
            };
            line(ui, text, p.secondary);
            choose_folder(ui, app, export);
        }
        Place::Midi => {
            let what = if app.has_keysound_tracks() { "All hits and keysounds" } else { "All hits" };
            line(
                ui,
                format!("{what} of [{open}] go as notes into one MIDI file, also the ones that are not saved yet. Your mapset stays as it is."),
                p.secondary,
            );
        }
    }
    false
}

/// An `.osz` has the open difficulty as it is saved. True when Save now was clicked.
fn save_first(ui: &mut egui::Ui, app: &Application, open: &str) -> bool {
    let text = match (app.has_dirty_beatmap(), app.has_dirty_keysounds()) {
        (true, _) => format!("[{open}] has unsaved changes. The .osz gets its last saved version, so save first."),
        (_, true) => "Your keysounds are not saved yet.".into(),
        _ => "The project is not saved yet.".into(),
    };
    ui.horizontal(|ui| {
        let clicked = crate::controls::enabled_ui(ui, !app.is_busy(), |ui| rows::small_button(ui, "Save now", false, 0.0).clicked()).inner;
        line(ui, text, crate::theme::palette().warning);
        clicked
    })
    .inner
}

fn choose_folder(ui: &mut egui::Ui, app: &Application, export: &mut Export) {
    let source = export.for_map.clone().unwrap_or_default();
    let default = written::hitsound_only_folder(app.data_root(), &source, app.project_hitsound_only_folder().as_deref());
    let chosen = &mut export.choices.hitsound_only_dir;
    ui.horizontal(|ui| {
        if rows::small_button(ui, "Choose folder…", false, 0.0).clicked()
            && let Some(folder) = rfd::FileDialog::new().set_title("Hitsound-only folder").pick_folder()
        {
            *chosen = Some(written::folder_in(folder, default.file_name().unwrap_or_default()));
        }
        let folder = crate::prompts::display_path(&chosen.as_ref().unwrap_or(&default).to_string_lossy());
        let text = RichText::new(&folder).size(12.0).color(crate::theme::palette().secondary);
        ui.add(egui::Label::new(text).truncate()).on_hover_text(&folder);
    });
}
