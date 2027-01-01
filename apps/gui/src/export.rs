//! The Export window: the other difficulties with what the check found for each, the settings beside
//! them, and one button. The check runs by itself after every change. Every step uses the
//! application's own calls (`request_export_preview`, `export_status`, `run_export`,
//! `listen_export_target`).

use dawsu_application::{Application, ExportPreview, ExportWriteMode, desktop_services::ExportCache};
use eframe::egui::{self, RichText, Stroke, vec2};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

mod changes;
mod choices;
#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/smoke_tests/export_window_cycle.rs"]
mod cycle_smoke;
pub(crate) mod default_copies;
mod found;
mod hit_timeline;
mod more_options;
mod own;
pub(crate) mod places;
pub(crate) mod rows;
mod section;
mod settings_panel;
#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/smoke_tests/export_window.rs"]
pub(crate) mod smoke;
mod verify_text;
pub(crate) mod words;
mod written;

use changes::Sections;
pub use choices::*;
use found::Results;
use hit_timeline::{Look, Playing, Sounds};
use places::Place;
use rows::{Ask, Row};
use words::Block;

/// Generate's name for the new hitsound difficulty (`HITSOUNDS_VERSION`).
pub const BASE_NAME: &str = "Hitsounds";
const NEW_DIFFICULTY: &str = "New hitsound difficulty";
/// The check starts this long after the last change.
const CHECK_AFTER: Duration = Duration::from_millis(300);
const WIDTH: f32 = 760.0;
const MARGIN: f32 = 16.0;

/// Everything a check depends on.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    source: PathBuf,
    generation: u64,
    version: u64,
    hs_mode: bool,
    targets: Vec<PathBuf>,
    choices: Choices,
    /// The part of the song, when only the cycle range is wanted and the markers make one.
    range: Option<section::Range>,
    /// The switch, and the drums picked for it.
    silent_hitnormals: dawsu_application::SilentHitnormals,
}

impl Key {
    fn of(app: &Application, choices: &Choices, targets: &[PathBuf]) -> Option<Self> {
        let document = app.document()?;
        Some(Self {
            source: document.path.clone(),
            generation: app.document_generation(),
            version: document.composer.history.version(),
            hs_mode: document.hs_mode,
            targets: included_targets(targets, choices),
            choices: choices.clone(),
            range: section::markers(app).ok().filter(|_| choices.cycle),
            silent_hitnormals: app.silent_hitnormals(),
        })
    }

    /// How many difficulties are switched on.
    fn count(&self) -> usize {
        self.targets.len() + usize::from(self.choices.base && !self.choices.cycle)
    }

    /// Only the cycle range is wanted, and the markers make none.
    fn no_range(&self) -> bool {
        self.choices.cycle && self.range.is_none()
    }
}

/// The window's state.
#[derive(Default)]
pub struct Export {
    pub open: bool,
    was_open: bool,
    choices: Choices,
    /// Choices to restore on leaving the cycle, including which mapper edits may be replaced.
    whole: Option<Choices>,
    for_map: Option<PathBuf>,
    /// The place to go to when the window opens, else it is the one from before.
    asked_for: Option<Place>,
    /// Where to is a MIDI file. The other places are the write mode in `choices`.
    midi: bool,
    /// The rows of My difficulties while another place has its own: the ones that are off, and
    /// whether the new hitsound difficulty is on.
    mine: (Vec<String>, bool),
    /// The rows wait until dawsu! knows where this difficulty was exported to before.
    finds_rows: bool,
    /// What the window shows now, and when the check of it starts.
    wanted: Option<Key>,
    due: Option<Instant>,
    /// The last check this window asked for.
    checked: Option<(u64, Key)>,
    /// Try again: write as soon as that check is done.
    write_next: bool,
    /// Where the next write puts the `.osz`.
    osz_target: Option<PathBuf>,
    /// The write this window started.
    writing: Option<u64>,
    /// Why the check or the write failed, in full.
    error: Option<String>,
    listen_error: Option<String>,
    cache: ExportCache,
    /// The difficulty that plays now, and whether it has started.
    listening: Option<(PathBuf, bool)>,
    settings: bool,
    /// The difficulty whose details are open.
    open_row: Option<PathBuf>,
    look: Look,
    sections: Sections,
    results: Results,
    size: crate::budget_bar::MapsetBytesProbe,
    /// The link to all warnings was clicked: the fold with them opens.
    reveal_warnings: bool,
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// `"Artist - Title (Mapper) [Insane].osu"` reads as `"Insane"`, else the name without `.osu`.
pub fn difficulty_name(path: &Path) -> String {
    let name = name_of(path);
    let stem = if name.len() >= 4 && name.as_bytes().get(name.len() - 4..).is_some_and(|ext| ext.eq_ignore_ascii_case(b".osu")) {
        &name[..name.len() - 4]
    } else {
        name.as_str()
    };
    match dawsu_foundation::path::difficulty_range(stem) {
        Some(version) if stem.ends_with(']') && !version.is_empty() => stem[version].to_string(),
        _ => stem.to_string(),
    }
}

/// How the check of what the window shows stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Check {
    /// It waits for a moment without changes, or runs.
    Busy,
    Done,
    Failed,
    /// Nothing is switched on, or a setting is not valid.
    None,
    /// Its difficulties are being written.
    Writing,
}

impl Export {
    /// Reads the choices kept with the map when another one is shown, and says so.
    fn follow_map(&mut self, app: &mut Application) -> bool {
        let path = app.document().map(|document| document.path.clone());
        if self.for_map == path {
            return false;
        }
        self.stop_listening(app);
        let choices: Choices = app.document().and_then(|document| document.export_choices()).cloned().map(Choices::from).unwrap_or_default();
        *self = Self {
            open: self.open,
            was_open: self.was_open,
            settings: self.settings,
            for_map: path,
            mine: (choices.left_out.clone(), choices.base),
            choices,
            asked_for: self.asked_for,
            cache: std::mem::take(&mut self.cache),
            ..Self::default()
        };
        true
    }

    fn stop_listening(&mut self, app: &mut Application) {
        if self.listening.take().is_some() {
            app.stop_export_listen();
        }
    }

    /// Listen ends with the song, and when its difficulty is switched off.
    fn follow_listening(&mut self, app: &mut Application) {
        let Some((target, started)) = &mut self.listening else { return };
        let new = self.results.new_difficulty.as_deref() == Some(target.as_path());
        let on = if new { self.choices.base } else { !self.choices.left_out.contains(&name_of(target)) };
        let playing = app.is_playing();
        if !on || (*started && !playing) {
            self.stop_listening(app);
        } else {
            *started |= playing;
        }
    }

    /// The window closes after a good write, whose message tells the rest. A failed one stays.
    fn follow_write(&mut self, app: &Application) {
        let Some(id) = self.writing else { return };
        let status = app.export_status();
        if status.write_id == Some(id) && status.writing {
            return;
        }
        self.writing = None;
        match status.write_error {
            Some(error) if status.write_id == Some(id) => self.error = Some(error.to_owned()),
            _ => self.open = false,
        }
    }

    /// A failed write used up a finished check. A failed check has none, and its result is unknown.
    fn write_failed(&self) -> bool {
        self.error.is_some() && self.checked.is_some()
    }

    /// Takes over a change. Runs before `follow_write`: a change made while Export writes must not
    /// clear the reason the write failed for.
    fn follow_key(&mut self, app: &mut Application, key: &mut Key) {
        if self.wanted.as_ref() != Some(key) {
            // Listen plays the part of the song it started with.
            if self.wanted.as_ref().is_some_and(|before| before.range != key.range) {
                self.stop_listening(app);
                if key.choices.cycle {
                    // A decision to replace the mapper's edits covered the previous range only.
                    self.choices.own = Default::default();
                    key.choices.own = Default::default();
                }
            }
            self.wanted = Some(key.clone());
            (self.error, self.listen_error, self.write_next) = (None, None, false);
            self.due = Some(Instant::now() + CHECK_AFTER);
        }
    }

    /// Starts the check when nothing has changed for a moment, and tells how it stands.
    fn follow_check(&mut self, ctx: &egui::Context, app: &mut Application, key: &Key, targets: &[PathBuf]) -> Check {
        if self.writing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
            return Check::Writing;
        }
        if self.finds_rows {
            ctx.request_repaint_after(Duration::from_millis(20));
            return Check::Busy;
        }
        if self.midi || !valid(&self.choices) || key.no_range() {
            return Check::None;
        }
        if self.error.is_some() && self.checked.is_none() && self.due.is_none() {
            return Check::Failed;
        }
        let status = app.export_status();
        let mine = self.checked.as_ref().is_some_and(|(id, checked)| checked == key && status.requested == Some(*id));
        let running = status.running || status.waiting;
        if mine && !running && self.due.is_none() {
            if status.error.is_some() {
                // Newer than the reason a write before it failed for.
                self.error = None;
                return Check::Failed;
            }
            match status.preview {
                Some(_) if !status.stale => return Check::Done,
                // The merge settings changed, or the write took the plan and failed.
                Some(_) => self.due = Some(Instant::now()),
                None if key.count() == 0 => return Check::None,
                None if self.error.is_some() => return Check::Failed,
                None => self.due = Some(Instant::now()),
            }
        }
        if let Some(due) = self.due {
            let now = Instant::now();
            if now >= due {
                self.due = None;
                self.check(app, key, targets);
            } else {
                ctx.request_repaint_after(due - now + Duration::from_millis(10));
            }
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if key.count() == 0 { Check::None } else { Check::Busy }
    }

    /// Asks for the check, which also keeps the choices for the whole song with the map.
    fn check(&mut self, app: &mut Application, key: &Key, targets: &[PathBuf]) {
        match app.request_export_preview(options(&self.choices, targets, key.range)) {
            Ok(id) => self.checked = Some((id, key.clone())),
            Err(error) => {
                self.checked = None;
                self.error = Some(error);
            }
        }
    }

    /// The settings are not for a MIDI file.
    fn shows_settings(&self) -> bool {
        self.settings && !self.midi
    }

    /// Whether Export packs an `.osz`, which can also be done with every difficulty switched off.
    fn osz(&self) -> bool {
        self.place() == Place::Osz
    }

    fn write(&mut self, app: &mut Application, preview: u64) {
        self.write_next = false;
        self.stop_listening(app);
        let started = match self.osz_target.take().filter(|_| self.osz()) {
            Some(target) => app.run_export_osz(preview, target),
            None => app.run_export_and_save(preview),
        };
        match started {
            Ok(id) => (self.writing, self.error) = (Some(id), None),
            Err(error) => self.error = Some(error),
        }
    }

    /// Keeps a change with the map whose check has not started yet. Those for the cycle range are not
    /// kept.
    fn keep_choices(&mut self, app: &mut Application, targets: &[PathBuf]) {
        if self.due.take().is_some() && !self.choices.cycle && valid(&self.choices) && app.document().is_some() {
            let _ = app.request_export_preview(options(&self.choices, targets, None));
        }
    }

    /// Whole song, or only the cycle range.
    fn choose_section(&mut self, app: &mut Application, targets: &[PathBuf], cycle: bool) {
        self.keep_choices(app, targets);
        if cycle {
            self.whole = Some(self.choices.clone());
            self.choices.cycle = true;
        } else if let Some(whole) = self.whole.take() {
            self.choices = whole;
        }
    }

    fn close(&mut self, app: &mut Application, targets: &[PathBuf]) {
        self.keep_choices(app, targets);
        if let Some(whole) = self.whole.take() {
            self.choices = whole;
        }
        app.cancel_export_preview();
        self.stop_listening(app);
        (self.was_open, self.open) = (false, false);
        (self.wanted, self.checked, self.writing, self.write_next) = (None, None, None, false);
        (self.error, self.listen_error) = (None, None);
        // Unlike the settings, a choice about the mapper's own changes counts for what was on screen.
        self.choices.own = Default::default();
        self.look = Look::default();
        self.sections.clear();
    }

    fn answer(&mut self, app: &mut Application, path: &Path, new: bool, ask: Ask) {
        match ask {
            Ask::Switch(on) if new => self.choices.base = on,
            Ask::Switch(on) => {
                let name = name_of(path);
                self.choices.left_out.retain(|left_out| *left_out != name);
                if !on {
                    self.choices.left_out.push(name);
                }
            }
            Ask::Open(open) => self.open_row = open.then(|| if new { PathBuf::from(NEW_DIFFICULTY) } else { path.to_path_buf() }),
            Ask::Seek(ms) => app.seek(ms.max(0.0)),
            Ask::Show(ms) => {
                app.seek(ms.max(0.0));
                self.look.show(ms);
            }
            Ask::Command(command) => app.command(command),
            Ask::SliderSounds(on) => self.choices.slider_audio = on,
            Ask::Own(ask) => own::choose(&mut self.choices.own, path, ask),
            Ask::Listen => {
                let playing = self.listening.as_ref().is_some_and(|(target, _)| target == path);
                self.stop_listening(app);
                self.listen_error = None;
                if !playing {
                    match app.listen_export_target(path) {
                        Ok(()) => {
                            self.listening = Some((path.to_path_buf(), false));
                            self.look.follow();
                        }
                        Err(error) => self.listen_error = Some(error),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
impl Export {
    /// Where the small timeline drawn in `time` has the hit of `difficulty` at `ms`.
    pub(crate) fn mark_for_test(&self, difficulty: &Path, ms: f64, time: egui::Rect) -> egui::Pos2 {
        self.results.of(difficulty).unwrap().timeline.place(&self.look, ms, time)
    }
}

/// `shown`: the rows of the timeline, whose names and order the small timelines take over.
pub fn window(ctx: &egui::Context, app: &mut Application, export: &mut Export, shown: &crate::timeline::Lanes) {
    if !export.open && !export.was_open {
        return;
    }
    let other_map = export.follow_map(app);
    let targets = export.cache.refresh_targets(app).to_vec();
    if export.open
        && let Some(place) = export.asked_for.take().or_else(|| (other_map || !export.was_open).then(|| export.place()))
    {
        export.go(app, place, &targets);
    }
    export.follow_records(app, &targets);
    export.was_open = true;
    export.follow_listening(app);
    let mut key = Key::of(app, &export.choices, &targets);
    if let Some(key) = &mut key {
        export.follow_key(app, key);
    }
    export.follow_write(app);
    let (Some(key), true) = (key, export.open) else {
        export.close(app, &targets);
        return;
    };
    let check = export.follow_check(ctx, app, &key, &targets);
    if check == Check::Done
        && let Some(preview) = app.export_status().preview
    {
        export.results.refresh(preview, || Sounds::of(app, shown));
    }
    match (check, app.export_status().preview.map(|preview| preview.id)) {
        (Check::Done, Some(preview)) if export.write_next => export.write(app, preview),
        (Check::Failed | Check::None, _) => export.write_next = false,
        _ => {}
    }
    draw(ctx, app, export, &key, &targets, check);
}

/// What the window asks for in one frame.
#[derive(Default)]
struct Asked {
    row: Option<(PathBuf, bool, Ask)>,
    copies: default_copies::Asked,
    silent: Option<bool>,
    /// Only the cycle range, or the whole song.
    cycle: Option<bool>,
    export: Option<u64>,
    /// Another place to export to.
    place: Option<Place>,
    /// Pack the mapset as it is saved, with every difficulty off.
    pack: bool,
    midi: bool,
    /// Save the open difficulty before the `.osz` is made.
    save: bool,
    again: bool,
}

fn draw(ctx: &egui::Context, app: &mut Application, export: &mut Export, key: &Key, targets: &[PathBuf], check: Check) {
    let p = crate::theme::palette();
    let mut open = true;
    let mut asked = Asked::default();
    let mut spec =
        crate::chrome::ModalSpec::new("export-window", "Export hitsounds", if export.shows_settings() { WIDTH + settings_panel::WIDTH } else { WIDTH });
    spec.body_margin = egui::Margin::ZERO;
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.header(|ui| {
            let from = difficulty_name(&key.source);
            let range = key.range.filter(|_| !export.midi);
            let counts = crate::status::source_counts_in(ctx, app, range);
            let part = if range.is_some() { " in the cycle range" } else { "" };
            let text =
                if key.no_range() && !export.midi { format!("from [{from}]") } else { format!("from [{from}] · {}{part}", words::hits(counts.moments)) };
            let title = ui.add(egui::Label::new(RichText::new(text).size(13.0).color(p.muted)).truncate());
            if counts.sounds > counts.moments {
                let note = format!("{} sounds · one hit per moment", counts.sounds);
                if ui.available_width() > 265. {
                    ui.label(RichText::new(note).size(12.).color(p.secondary));
                } else {
                    title.on_hover_text(note);
                }
            }
        });
        m.body(|ui| body(ui, app, export, key, targets, check, &mut asked));
        let mut close = false;
        m.footer(|ui| close = footer(ui, app, export, key, check, &mut asked));
        if close {
            m.close();
        }
    });
    // A cached row stays visible while checking. Only the finished check can authorize an overwrite.
    if let Some((path, new, ask)) = asked.row
        && (!matches!(ask, Ask::Own(_)) || (check == Check::Done && asked.cycle.is_none() && export.choices == key.choices))
    {
        export.answer(app, &path, new, ask);
    }
    if let Some((name, write)) = asked.copies.choice {
        app.choose_default_copy(name.as_deref(), write);
    }
    if let Some(ms) = asked.copies.seek {
        app.seek(ms.max(0.0));
    }
    if let Some(on) = asked.silent {
        app.set_silent_hitnormals(on);
    }
    if let Some(cycle) = asked.cycle {
        export.choose_section(app, targets, cycle);
    }
    if asked.again {
        // After a failed check the mapper has not seen what Export would do, so it only checks.
        let write = export.write_failed();
        // Cancelling the Save dialog leaves the reason in the window.
        if !write || !export.osz() || export.pick_osz(app) {
            (export.write_next, export.error, export.due) = (write, None, Some(Instant::now()));
        }
    }
    if let Some(preview) = asked.export
        && (!export.osz() || export.pick_osz(app))
    {
        export.write(app, preview);
    }
    if asked.pack && export.pick_osz(app) {
        export.pack_saved_map(app);
    }
    if asked.midi {
        export.write_midi(app);
    }
    if asked.save {
        app.save();
    }
    if let Some(place) = asked.place {
        export.go(app, place, targets);
    }
    if !open {
        export.close(app, targets);
    }
}

fn body(ui: &mut egui::Ui, app: &Application, export: &mut Export, key: &Key, targets: &[PathBuf], check: Check, asked: &mut Asked) {
    let p = crate::theme::palette();
    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
    let status = app.export_status();
    let settings = export.shows_settings();
    let error = export.error.as_deref().or(status.error.filter(|_| check == Check::Failed)).or(export.listen_error.as_deref());
    let width = ui.available_width();
    let error_ink = crate::schemes::text_on(p.error, p.panel.lerp_to_gamma(p.error, 0.12));
    let error =
        error.filter(|_| !export.midi).map(|error| ui.painter().layout(error.to_owned(), egui::FontId::proportional(12.5), error_ink, width - 2.0 * MARGIN));
    let error_h = error.as_ref().map_or(0.0, |error| error.size().y + 16.0);
    let preview = status.preview.filter(|_| check == Check::Done);
    let size = map_size(ui.ctx(), app, export, preview);
    let warnings = if export.midi { Vec::new() } else { written::warnings(preview, size) };
    let top = egui::Frame::NONE.inner_margin(egui::Margin { left: MARGIN as i8, right: MARGIN as i8, top: 10, bottom: 10 }).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        asked.place = places::draw(ui, export.place());
    });
    let edge = top.response.rect;
    ui.painter().line_segment([edge.left_bottom(), edge.right_bottom()], Stroke::new(1.0, p.border));
    // What stays in view under the list takes the height it had in the frame before.
    let pinned_id = egui::Id::unique("export-stays-in-view");
    let pinned_h = ui.data(|data| data.get_temp::<f32>(pinned_id)).unwrap_or(96.0);
    // The same height with and without an open row, so the window does not move under the pointer.
    let height = (ui.available_height().min(if settings { 640.0 } else { 580.0 } - edge.height()) - error_h - pinned_h).max(80.0);
    let settings_w = if settings { settings_panel::WIDTH } else { 0.0 };
    let list_w = ui.available_width() - settings_w;
    let scroll = |salt: &str| egui::ScrollArea::vertical().id_salt(salt).max_height(height).auto_shrink(false);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(list_w, height), egui::Layout::top_down(egui::Align::LEFT), |ui| {
            scroll("export-list").show(ui, |ui| {
                egui::Frame::NONE.inner_margin(egui::Margin::same(MARGIN as i8)).show(ui, |ui| {
                    ui.set_width(list_w - 2.0 * MARGIN);
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    if export.midi {
                        return;
                    }
                    list(ui, app, export, targets, check, asked);
                    if export.osz() && key.count() == 0 {
                        crate::budget_bar::show_bancho_budget_bar(ui, "Size of the map", size.bytes, size.limit, None);
                    }
                    if let Some(preview) = preview {
                        let backups = crate::prompts::display_path(&app.backups_folder().to_string_lossy());
                        asked.copies = written::fold(ui, preview, &warnings, size, &backups, &mut export.reveal_warnings);
                    }
                });
            });
        });
        if !settings {
            return;
        }
        let rect = egui::Rect::from_min_size(ui.cursor().min, vec2(settings_w, height));
        ui.painter().rect_filled(rect, 0.0, p.chrome);
        ui.painter().line_segment([rect.left_top(), rect.left_bottom()], Stroke::new(1.0, p.border));
        ui.allocate_ui_with_layout(rect.size(), egui::Layout::top_down(egui::Align::LEFT), |ui| {
            scroll("export-settings").show(ui, |ui| {
                egui::Frame::NONE.inner_margin(egui::Margin::same(MARGIN as i8)).show(ui, |ui| {
                    ui.set_width(settings_w - 2.0 * MARGIN);
                    let plan = status.preview.map(|preview| &preview.plan).filter(|_| check == Check::Done);
                    let ends = plan.map(|plan| plan.targets.iter().map(|target| target.mute_candidates).sum());
                    asked.silent = settings_panel::draw(ui, &mut export.choices, ends, app.preferences().silent_hitnormals, app.is_silent_by_drum());
                });
            });
        });
    });
    if let Some(error) = error {
        let (rect, response) = ui.allocate_exact_size(vec2(width, error_h), egui::Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, error.text()));
        ui.painter().rect_filled(rect, 0.0, p.error.gamma_multiply(0.12));
        ui.painter().galley(rect.min + vec2(MARGIN, 8.0), error, error_ink);
    }
    let top = ui.cursor().top();
    ui.painter().line_segment([egui::pos2(ui.cursor().left(), top), egui::pos2(ui.cursor().left() + width, top)], Stroke::new(1.0, p.border));
    let pinned = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(MARGIN as i8, 8)).show(ui, |ui| {
        ui.set_width(width - 2.0 * MARGIN);
        ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
        if !export.midi {
            asked.cycle = section::draw(ui, export.choices.cycle, section::markers(app));
        }
        asked.save = places::says(ui, app, export, key, preview);
        if written::warning_line(ui, &warnings, preview.is_some()) {
            export.reveal_warnings = true;
        }
    });
    let drawn_h = pinned.response.rect.height();
    if (drawn_h - pinned_h).abs() > 0.5 {
        ui.data_mut(|data| data.insert_temp(pinned_id, drawn_h));
        ui.ctx().request_discard("the part under the Export list changed its height");
    }
}

fn list(ui: &mut egui::Ui, app: &Application, export: &mut Export, targets: &[PathBuf], check: Check, asked: &mut Asked) {
    let p = crate::theme::palette();
    let preview = app.export_status().preview.filter(|_| check == Check::Done);
    let at = Playing::of(app);
    let cycle = export.choices.cycle;
    // Without a range, the last result is the one of another part of the song.
    let no_range = export.wanted.as_ref().is_some_and(Key::no_range);
    let no_result = no_range || check == Check::Failed && !export.write_failed();
    ui.label(RichText::new("Copy to").size(12.5).family(crate::theme::semi_family()).color(p.secondary));
    if targets.is_empty() {
        ui.label(RichText::new("This mapset has no other difficulty yet.").size(13.0).color(p.secondary));
    }
    let new = export.results.new_difficulty.clone().unwrap_or_else(|| PathBuf::from(NEW_DIFFICULTY));
    for (path, is_new) in targets.iter().map(|path| (path, false)).chain([(&new, true)]) {
        let name = if is_new { NEW_DIFFICULTY.to_owned() } else { difficulty_name(path) };
        let on = if is_new { export.choices.base && !cycle } else { !export.choices.left_out.contains(&name_of(path)) };
        let planned = preview.and_then(|preview| preview.plan.files.iter().find(|file| file.path == *path));
        let row = Row {
            name: &name,
            path,
            on,
            open: export.open_row.as_deref() == Some(if is_new { Path::new(NEW_DIFFICULTY) } else { path }),
            listening: export.listening.as_ref().is_some_and(|(target, _)| target == path),
            checking: check == Check::Busy,
            current: preview.is_some(),
            found: export.results.of(path).filter(|_| !no_result),
            changes: planned.map(|file| file.diff_summary()),
            replaces: is_new && export.choices.write_mode == ExportWriteMode::Direct && planned.is_some_and(|file| file.expected.is_some()),
            slider_sounds: is_new.then_some(export.choices.slider_audio),
            unavailable: (is_new && cycle).then_some(words::WHOLE_ONLY),
            chosen: own::Chosen::of(&export.choices.own, path),
            into_mapset: export.choices.write_mode != ExportWriteMode::HitsoundOnly,
        };
        if let Some(ask) = rows::draw(ui, &row, &mut export.look, at, &mut export.sections) {
            asked.row = Some((path.clone(), is_new, ask));
        }
    }
}

fn map_size(ctx: &egui::Context, app: &Application, export: &mut Export, preview: Option<&ExportPreview>) -> written::Size {
    let revision = app.document_generation().wrapping_mul(31).wrapping_add(preview.map_or(0, |preview| preview.id));
    let now = export.size.poll(ctx, export.for_map.as_deref().and_then(Path::parent), revision);
    let after = |now| match preview {
        Some(preview) if export.choices.write_mode != ExportWriteMode::HitsoundOnly => {
            dawsu_application::osz_budget::projected_export_bytes(now, preview.plan.staged_new_bytes(), preview.stale_archive_bytes)
        }
        _ => now,
    };
    written::Size { bytes: now.map(after), limit: app.bancho_osz_limit_bytes() }
}

/// Answers whether to close the window.
fn footer(ui: &mut egui::Ui, app: &Application, export: &mut Export, key: &Key, check: Check, asked: &mut Asked) -> bool {
    let p = crate::theme::palette();
    let status = app.export_status();
    let plan = status.preview.map(|preview| &preview.plan).filter(|_| check == Check::Done);
    let skipped = plan.map_or(0, |plan| plan.skipped.len());
    let writing = export.writing.is_some();
    let busy = !writing && app.is_busy();
    let blocked = words::blocked(if export.midi {
        // It is made from what is on screen, so there is nothing to check.
        Block { writing, busy, ..Block::default() }
    } else {
        Block {
            invalid: !valid(&export.choices),
            no_range: key.no_range(),
            // An `.osz` of the mapset as it is saved is no export of a range.
            none_on: key.count() == 0 && (key.choices.cycle || !export.osz()),
            writing,
            busy,
            checking: check == Check::Busy,
            failed: plan.is_some_and(|plan| !plan.verification.passed),
            none_written: key.count() > 0 && skipped == key.count(),
        }
    });
    if !export.midi && rows::icon_button(ui, Some("Settings"), "Settings", export.settings, 0.0).clicked() {
        export.settings = !export.settings;
    }
    let failed = !export.midi && (export.error.is_some() || check == Check::Failed);
    let mut close = false;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if failed {
            asked.again = crate::chrome::primary_button(ui, "Try again", !app.is_busy() && !key.no_range()).clicked();
        } else {
            let label = match export.place() {
                Place::Midi => places::EXPORT_MIDI.into(),
                Place::Osz => words::EXPORT_OSZ.into(),
                _ => words::export_label(key.count() - skipped),
            };
            if crate::chrome::primary_button(ui, &label, blocked.is_none()).clicked() {
                asked.midi = export.midi;
                // The preview still there just after the last difficulty was switched off is an old one.
                asked.pack = export.osz() && key.count() == 0;
                asked.export = status.preview.map(|preview| preview.id).filter(|_| !asked.pack && !asked.midi);
            }
        }
        close = crate::chrome::secondary_button(ui, "Close", true).clicked();
        if let Some(reason) = blocked.filter(|_| !failed) {
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(reason).size(12.0).color(p.muted)).truncate());
        }
    });
    close
}
