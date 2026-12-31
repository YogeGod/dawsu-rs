//! The start screen: the song list with everything around it. It shows while no difficulty is
//! open, or from File › Start screen. `list` is the list itself, `open_song` the unfolded song.
//!
//! The mapsets are read through `Application::show_mapset_peeks` and never changed here.

use crate::map_scene::scene::Scene;
use crate::theme;
use dawsu_application::desktop_services::SongsIndexCache;
use dawsu_application::project_file::is_project_file;
use dawsu_application::songs_index::{SongDiffEntry, SongMapsetEntry};
use dawsu_application::{Application, RecoveryOffer};
use eframe::egui::{self, Rect, pos2, vec2};
use filters::Filters;
use library::Library;
use list::{Act, List};
use panel::{Pick, mapset_panel, open_pick};
use std::path::{Path, PathBuf};

mod copies;
mod filters;
mod footer;
mod headings;
mod library;
mod lines;
mod list;
mod open_song;
mod panel;
mod pick;
mod project_offer;
mod recent;
mod setup;
mod song;
mod song_row;
mod songs_empty;
mod thumbs;
mod toolbar;
pub(crate) mod top_actions;

#[cfg(test)]
pub(crate) use open_song::OPEN;
pub(crate) use open_song::{PICTURE_H, SLOT_H};

/// `recentMapName`: "Artist - Title (Creator) [Difficulty].osu" gives the map and "[Difficulty]";
/// any other name shows whole.
pub fn recent_map_name(path: &str) -> (String, String) {
    let base = path.rsplit(['\\', '/']).next().unwrap_or("");
    let lower = base.to_ascii_lowercase();
    let file = if lower.ends_with(".osu") || lower.ends_with(".osz") { &base[..base.len() - 4] } else { base };
    // The difficulty is the last [..], after a (creator) with no parentheses inside.
    if let Some(name) = dawsu_foundation::path::difficulty_range(file).filter(|_| file.ends_with(']')) {
        let (before, difficulty) = file.split_at(name.start - 1);
        let before = before.trim_end();
        if before.ends_with(')')
            && let Some(paren) = before.rfind('(')
            && !before[paren + 1..before.len() - 1].contains(['(', ')'])
        {
            let name = before[..paren].trim_end();
            if !name.is_empty() {
                return (name.to_string(), difficulty.to_string());
            }
        }
    }
    (file.to_string(), String::new())
}

/// `isHitsoundVersion`: a difficulty named for hitsounds ("Hitsounds", "HS", "Insane HS").
pub fn is_hitsound_version(version: &str) -> bool {
    let v = version.trim().to_lowercase();
    !v.is_empty() && (v.contains("hitsound") || v == "hs" || v.ends_with(" hs") || v.contains("[hs]"))
}

/// A count with thousands grouped by commas.
pub(crate) fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `mapsetHeading`: "Artist - Title", else whichever there is, else the folder.
pub fn mapset_heading(artist: &str, title: &str, folder: &str) -> String {
    match (artist.trim(), title.trim()) {
        ("", "") => folder.to_string(),
        (a, "") => a.to_string(),
        ("", t) => t.to_string(),
        (a, t) => format!("{a} - {t}"),
    }
}

/// A recovery copy's time in UTC.
fn created_text(created_ms: u64) -> String {
    let secs = created_ms / 1000;
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (year, month, day) = crate::crash::civil_from_days(days as i64);
    format!("{year}-{month:02}-{day:02} {:02}:{:02} UTC", rest / 3600, rest % 3600 / 60)
}

/// The start screen's own state.
#[derive(Default)]
pub struct Start {
    pub(crate) copies: copies::Copies,
    /// File › Start screen was picked while a difficulty is open (Resume editing goes back).
    pub home: bool,
    /// The setup steps were dismissed; `None` until the marker in the data folder is read.
    dismissed: Option<bool>,
    /// Open from osu! was clicked: `Native::poll_osu_link` finds the map on its worker.
    open_from_osu: bool,
    practice_tried: bool,
    offer: project_offer::ProjectOffer,
    filters: Filters,
    /// The star range while a slider is dragged.
    stars_held: Option<(f64, f64)>,
    library: Library,
    /// The recent maps, checked on a worker (never the disk in the frame).
    recent: recent::Recent,
    /// The unsaved copies, read again every 2 s, not every frame.
    disk: Option<Disk>,
    thumbs: thumbs::Thumbs,
    list: List,
    /// The list has pictures, sounds or folders in memory.
    shown: bool,
    /// The mapset of the New hitsound difficulty… dialog, and its timing difficulty.
    intake: Option<SongMapsetEntry>,
    reference: Option<String>,
    /// The list takes keys: no window or menu is over it.
    pub(crate) takes_keys: bool,
    /// A map that opens without a zoom: the list goes away once it is there.
    pub(crate) leaving: Option<crate::zoom::Leaving>,
}

struct Disk {
    at: f64,
    recovery: Result<Vec<RecoveryOffer>, String>,
}

impl Start {
    /// Open from osu! was clicked since the last call (the worker that finds the map runs once).
    pub(crate) fn take_open_from_osu(&mut self) -> bool {
        std::mem::take(&mut self.open_from_osu)
    }

    /// Another screen shows: the song stops, and pictures and waveforms leave the memory. The
    /// search, the unfolded song and the place in the list stay.
    pub(crate) fn leave(&mut self, app: &mut Application) {
        if std::mem::take(&mut self.shown) {
            self.thumbs = thumbs::Thumbs::default();
            self.list.leave();
            app.show_listed_song(None);
            app.show_mapset_peeks(&[]);
        }
    }

    /// The unfolded song as a picture that can move, when `path` is one of its difficulties and all
    /// of them are read.
    pub(crate) fn scene(&self, app: &Application, path: &Path) -> Option<Scene> {
        self.list.scene(app, path)
    }

    /// Unfolds this mapset, for the way back from its Overview.
    pub(crate) fn show_mapset(&mut self, ctx: &egui::Context, folder: &Path) {
        self.list.show_mapset(ctx, folder);
    }

    /// Where the unfolded song was drawn, and the part of the screen the list has.
    pub(crate) fn open_rect(&self) -> Option<Rect> {
        self.list.open_rect
    }

    pub(crate) fn list_view(&self) -> Option<Rect> {
        self.list.view
    }

    /// Only the ranked mapsets, by difficulty, for the README's picture.
    #[cfg(test)]
    pub(crate) fn show_ranked(&mut self) {
        use dawsu_application::songs_filter::{GroupMode, SortMode};
        self.filters = Filters { group: GroupMode::RankedStatus, wanted_group: "Ranked".into(), sort: SortMode::Difficulty, ..Filters::default() };
    }

    /// Scrolls the unfolded song to `y` under the top of the list, for the README's picture.
    #[cfg(test)]
    pub(crate) fn put_open_song(&mut self, y: f32) {
        self.list.put = Some(y);
    }

    /// The songs are found and nothing on screen is being read, for the README's picture.
    #[cfg(test)]
    pub(crate) fn is_quiet(&self, app: &Application) -> bool {
        self.library.result.is_some() && !self.library.is_searching() && !app.mapset_peeks_in_flight() && !app.listed_song().loading
    }

    /// Everything on screen is read, for the pictures.
    #[cfg(test)]
    pub(crate) fn is_settled(&self, app: &Application) -> bool {
        let read = !self.recent.songs.is_empty() && self.recent.songs.iter().all(|song| !song.checking) && self.list.open_folder().is_some();
        read && self.library.result.is_some() && !self.library.is_searching() && !app.mapset_peeks_in_flight() && !app.listed_song().loading
    }

    /// dawsu! made a new difficulty and opened it: the song list looks for it, and a message has the
    /// name it got.
    pub(crate) fn difficulty_created(&mut self, app: &Application) {
        self.library.expire();
        let Some(made) = app.document() else { return };
        let name = made.file.value("Metadata", "Version").unwrap_or_default();
        let folder = made.path.parent().map(dawsu_foundation::display_path).unwrap_or_default();
        crate::toasts::show(crate::toasts::Input {
            tone: "success",
            title: format!("Created [{}]", name.trim()),
            body: format!("The new difficulty is in {folder}"),
            ..Default::default()
        });
    }

    /// The Songs index cache the Songs list filled, or `None` when the Start screen never searched
    /// (the Mapset overview's star ratings; reads only, never builds or scans).
    pub(crate) fn songs_cache(&self) -> Option<SongsIndexCache> {
        self.library.cache()
    }

    /// Looks again which recent maps and unsaved copies there are, every 2 s and after a change.
    fn read_disk(&mut self, ctx: &egui::Context, app: &Application) {
        let now = ctx.input(|i| i.time);
        self.recent.poll();
        let due = self.disk.as_ref().is_none_or(|d| now - d.at > 2.0);
        let offers = if due && app.document().is_none() { app.recovery_offers() } else { Ok(Vec::new()) };
        if due {
            if self.disk.as_ref().map(|d| &d.recovery) != Some(&offers) {
                self.recent.offers_changed();
            }
            self.disk = Some(Disk { at: now, recovery: offers });
        }
        let copies = self.disk.iter().filter_map(|d| d.recovery.as_ref().ok()).flatten().map(|offer| offer.source.clone());
        let mut maps: Vec<PathBuf> = Vec::new();
        for map in copies.filter(|map| !map.as_os_str().is_empty()).chain(app.preferences().recent.iter().cloned()) {
            if !maps.contains(&map) {
                maps.push(map);
            }
        }
        if due || !self.recent.matches(&maps) {
            self.recent.check(maps, ctx);
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(2));
    }

    fn open(&mut self, app: &mut Application, path: PathBuf) {
        app.request_open(path);
        self.home = false;
    }
}

/// What the start screen asks of the app beyond the backend calls it makes itself.
pub enum Ask {
    Preferences(&'static str),
    UndoRevert,
    /// The open map was picked: show its mapset.
    OpenMapset,
    /// A map was picked in the list.
    Open(PathBuf),
}

/// `path` is the open map or project, also when a linked Songs folder or a short name spells it
/// another way. It asks the disk: not for every frame.
pub(crate) fn is_open_map(app: &Application, path: &Path) -> bool {
    let open = [app.project_file(), app.document().map(|open| open.path.as_path())];
    let names = [Some(recent::folder_key(path)), path.canonicalize().ok().map(|real| recent::folder_key(&real))];
    open.into_iter().flatten().any(|open| names.contains(&Some(recent::folder_key(open))))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The list's keys. In the search box only the ones it does not need itself.
fn read_key(ctx: &egui::Context, start: &Start) -> Option<list::Key> {
    let searching = ctx.memory(|m| m.has_focus(toolbar::search_id()));
    if !start.takes_keys || start.intake.is_some() || egui::Popup::is_any_open(ctx) || (ctx.egui_wants_keyboard_input() && !searching) {
        return None;
    }
    let keys = [
        (egui::Key::ArrowDown, list::Key::Down),
        (egui::Key::ArrowUp, list::Key::Up),
        (egui::Key::Enter, list::Key::Open),
        (egui::Key::Space, list::Key::Listen),
    ];
    let mut keys = keys.into_iter().filter(|(_, does)| !searching || *does != list::Key::Listen);
    ctx.input_mut(|i| keys.find(|(key, _)| i.consume_key(egui::Modifiers::NONE, *key)).map(|(_, does)| does))
}

/// Draws the start screen into `ui`. Returns what the app should open beside it.
pub fn show(ui: &mut egui::Ui, app: &mut Application, start: &mut Start) -> Option<Ask> {
    let ctx = ui.ctx().clone();
    start.shown = true;
    start.read_disk(&ctx, app);
    start.thumbs.poll(&ctx);
    let still = crate::overview_screen::is_still(ui, app);
    let songs_folder = Some(app.preferences().songs_folder.clone()).filter(|folder| !folder.as_os_str().is_empty());
    if let Some(folder) = &songs_folder {
        let root = app.data_root().to_path_buf();
        start.library.update(&ctx, &root, folder, &start.filters);
    }
    let offers: Vec<RecoveryOffer> = start.disk.iter().filter_map(|d| d.recovery.as_ref().ok()).flatten().cloned().collect();
    start.recent.update(&offers, &start.library, start.filters.is_plain(), songs_folder.as_deref());
    if app.mapset_peeks_in_flight() || start.library.is_searching() || app.listed_song().loading {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
    if app.is_listed_song_playing() {
        ctx.request_repaint();
    }
    // The unfolded song's picture colors the greys of this screen, as on the Overview.
    let picture = start.list.picture(&ctx, app, still);
    let plain = theme::palette();
    let p = picture.tint.map_or(plain, |tint| crate::map_scene::hue::shifted(&plain, tint, picture.shown));
    let ask = theme::with_palette(p, || {
        ui.style_mut().visuals = theme::visuals_for(&p);
        body(ui, app, start, songs_folder.as_deref(), &offers, &picture, still)
    });
    crate::start_drop::paint_overlay(&ctx, app.is_busy());
    intake(&ctx, app, start);
    ask
}

fn body(
    ui: &mut egui::Ui,
    app: &mut Application,
    start: &mut Start,
    songs_folder: Option<&Path>,
    offers: &[RecoveryOffer],
    picture: &crate::map_scene::background::Picture,
    still: bool,
) -> Option<Ask> {
    let p = theme::palette();
    let busy = app.is_busy();
    // Private reminders above the song list have already consumed their space.
    let area = ui.available_rect_before_wrap();
    ui.painter().rect_filled(area, 0.0, p.canvas);
    let key = read_key(ui.ctx(), start);
    start.list.enter_waits &= start.takes_keys && start.intake.is_none() && !egui::Popup::is_any_open(ui.ctx());
    let mut ask = None;

    let bar = Rect::from_min_size(area.min, vec2(area.width(), toolbar::HEIGHT));
    let collections = start.library.result.as_ref().map(|list| list.collections.clone()).unwrap_or_default();
    let cx = toolbar::Cx {
        busy,
        resume: start.home && app.document().is_some(),
        collections: &collections,
        reading: start.library.is_refreshing(),
        names_w: crate::map_scene::layout::names_width(area.width()),
    };
    match toolbar::show(ui, bar, &mut start.filters, &mut start.stars_held, &cx, &p) {
        Some(toolbar::Ask::Resume) => start.home = false,
        Some(toolbar::Ask::Folders) => ask = Some(Ask::Preferences("folders")),
        Some(toolbar::Ask::Refresh) => {
            start.library.refresh();
            start.thumbs = thumbs::Thumbs::default();
            app.recheck_mapset_peeks();
        }
        None => {}
    }

    let foot = Rect::from_min_max(pos2(area.left(), area.bottom() - footer::HEIGHT), area.max);
    let marker = app.data_root().join("start-checklist-dismissed");
    let dismissed = *start.dismissed.get_or_insert_with(|| marker.is_file());
    let prefs = app.preferences();
    let setup = setup::Setup {
        output_device: app.device_name(),
        songs_folder: &dawsu_foundation::display_path(&prefs.songs_folder),
        key_preset: &prefs.key_preset,
        first_launch: app.first_launch(),
        recent: prefs.recent.len(),
        has_document: app.document().is_some(),
        practice_tried: start.practice_tried,
    };
    match footer::show(ui, foot, &setup, dismissed, busy, &p) {
        Some(footer::Ask::Step("tryPractice")) => run(app, start, top_actions::Ask::Practice),
        Some(footer::Ask::Step(tab)) => ask = Some(Ask::Preferences(tab)),
        Some(footer::Ask::Dismiss) => {
            start.dismissed = Some(true);
            let _ = std::fs::create_dir_all(app.data_root()).map(|()| dawsu_foundation::safe_write::write_new(&marker, b"1"));
        }
        None => {}
    }

    let view = Rect::from_min_max(bar.left_bottom(), foot.right_top());
    let mut inner = ui.new_child(egui::UiBuilder::new().id_salt("song-list-view").max_rect(view));
    inner.set_clip_rect(view.intersect(ui.clip_rect()));
    let recovery_error = start.disk.as_ref().and_then(|d| d.recovery.as_ref().err()).cloned();
    let cx = list::Cx {
        library: &start.library,
        filters: &start.filters,
        recent: &start.recent.songs,
        recovery: offers,
        recovery_error: recovery_error.as_deref(),
        songs_folder,
        busy,
        undo_revert: app.document().is_none() && app.can_undo_revert(),
        still,
    };
    let act = start.list.show(&mut inner, app, &mut start.thumbs, &cx, key, picture);
    app.show_mapset_peeks(&start.list.folders);
    match act {
        // Already open: opening it again would ask about unsaved changes and read it anew.
        Some(Act::Open(path)) if is_open_map(app, &path) => {
            start.home = false;
            ask = Some(Ask::OpenMapset);
        }
        Some(Act::Open(path)) => ask = Some(Ask::Open(path)),
        Some(Act::Create(reference, starter)) => open_pick(app, start, Pick::Create(reference, starter)),
        Some(Act::CreateDialog(folder)) => start.intake = known_mapset(app, &folder),
        Some(Act::Restore(id)) => {
            start.offer.restoring = true;
            copy_done(app, start, |app| app.restore_recovery(&id));
        }
        Some(Act::Discard(id)) => copy_done(app, start, |app| app.discard_recovery(&id)),
        Some(Act::Locate(map)) => ask = locate(app, &map).map(Ask::Open),
        Some(Act::Group(title)) => start.filters.wanted_group = title,
        Some(Act::ClearFilters) => start.filters.clear(),
        Some(Act::ChooseFolder) => songs_empty::choose_songs_folder(app),
        Some(Act::UndoRevert) => ask = Some(Ask::UndoRevert),
        None => {}
    }
    ask
}

/// Restore or Discard: the copies are read again at once.
fn copy_done(app: &mut Application, start: &mut Start, run: impl FnOnce(&mut Application) -> Result<(), String>) {
    start.disk = None;
    if let Err(error) = run(app) {
        app.set_error(Some(error));
    }
}

/// Asks where a recent map or project moved to. Returns what to open.
fn locate(app: &mut Application, map: &Path) -> Option<PathBuf> {
    if is_project_file(map) {
        let dialog = rfd::FileDialog::new().set_title("Find the moved project").add_filter("dawsu! project", &["dawsuhs"]);
        let file = dialog.pick_file()?;
        app.update_preferences(|p| p.recent.retain(|known| known != map));
        return Some(file);
    }
    let folder = rfd::FileDialog::new().set_title("Find the moved mapset folder").pick_folder()?;
    match app.relink_moved_mapset(map, &folder) {
        Ok(relinked) => Some(PathBuf::from(relinked.new_path)),
        Err(error) => {
            app.set_error(Some(error));
            None
        }
    }
}

/// Runs a button of the top bar.
pub(crate) fn run(app: &mut Application, start: &mut Start, ask: top_actions::Ask) {
    match ask {
        top_actions::Ask::OpenFile => {
            if let Some(paths) = rfd::FileDialog::new().add_filter("osu! difficulty, mapset or dawsu! project", &["osu", "osz", "dawsuhs"]).pick_files()
                && !paths.is_empty()
            {
                app.request_open_many(paths);
                start.home = false;
            }
        }
        top_actions::Ask::Create => {
            if let Some(path) = rfd::FileDialog::new().set_title("Pick a difficulty of the mapset").add_filter("osu! difficulty", &["osu"]).pick_file() {
                create_for(app, start, &path);
            }
        }
        // Found on a worker, as the menu's (`Native::poll_osu_link`); a failure shows a toast.
        top_actions::Ask::OpenFromOsu => start.open_from_osu = true,
        top_actions::Ask::Copies => start.copies.titles(),
        top_actions::Ask::Practice => {
            app.request_open_practice_mapset();
            // Refused (unsaved changes): its error shows and the start screen stays.
            if app.is_busy() || app.has_pending_open() {
                start.practice_tried = true;
                start.home = false;
            }
        }
    }
}

/// The dialog for the mapset a picked difficulty is in.
fn create_for(app: &mut Application, start: &mut Start, picked: &Path) {
    use dawsu_application::desktop_services::{MapsetInspectResult, inspect_mapset_folder};
    match picked.parent().map(inspect_mapset_folder) {
        Some(Ok(MapsetInspectResult::Open { path })) => start.open(app, path),
        Some(Ok(MapsetInspectResult::Choose { folder, artist, title, creator, difficulties })) => {
            let diffs = difficulties.into_iter().map(|d| (d.version, d.path, d.mode)).collect();
            start.reference = None;
            start.intake = Some(mapset(&folder, artist, title, creator, diffs));
        }
        Some(Err(error)) => app.set_error(Some(error)),
        None => {}
    }
}

/// The dialog's mapset, from what the list has read of its folder.
fn known_mapset(app: &Application, folder: &Path) -> Option<SongMapsetEntry> {
    let peek = app.mapset_peek(folder)?;
    let first = peek.rows.first()?;
    let (artist, title) = (String::new(), recent_map_name(&first.path.to_string_lossy()).0);
    let diffs = peek.rows.iter().map(|row| (row.version.clone(), row.path.clone(), u8::try_from(row.mode).unwrap_or(u8::MAX))).collect();
    Some(mapset(folder, artist, title, first.creator.clone(), diffs))
}

fn mapset(folder: &Path, artist: String, title: String, creator: String, difficulties: Vec<(String, PathBuf, u8)>) -> SongMapsetEntry {
    let diffs =
        difficulties.into_iter().map(|(version, path, mode)| SongDiffEntry { version, path: path.to_string_lossy().into_owned(), mode, stars: 0.0 }).collect();
    let folder = folder.to_string_lossy().into_owned();
    SongMapsetEntry { set_id: 0, artist, title, creator, tags: String::new(), folder, diffs, ranked: false }
}

fn intake(ctx: &egui::Context, app: &mut Application, start: &mut Start) {
    let Some(set) = start.intake.clone() else { return };
    let busy = app.is_busy();
    let mut pick = None;
    let mut open = true;
    let heading = mapset_heading(&set.artist, &set.title, &set.folder);
    let spec = crate::chrome::ModalSpec::new("start-intake", &heading, 560.0);
    crate::chrome::modal_frame(ctx, spec, &mut open, |m| {
        m.body(|ui| {
            pick = mapset_panel(ui, &set, &mut start.reference, busy);
        });
        let mut close_now = false;
        m.footer(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if crate::chrome::secondary_button(ui, "Close", true).clicked() {
                    close_now = true;
                }
            });
        });
        if close_now {
            m.close();
        }
    });
    if !open {
        start.intake = None;
    }
    if let Some(pick) = pick {
        start.intake = None;
        open_pick(app, start, pick);
    }
}

#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/start/list_tests.rs"]
mod list_tests;
#[cfg(test)]
#[path = "../../../tests/apps/gui/unit/start/tests.rs"]
mod tests;
