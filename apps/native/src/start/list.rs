//! The song list: Recent, then the Songs folder, with one song unfolded. Only the rows on screen
//! are made, and only their folders are read.

use super::filters::Filters;
use super::headings::{group, heading, say};
use super::library::Library;
use super::lines::{Block, HEADING_H, Lines, Message, OPEN_GAP, ROW_H, Section};
use super::open_song::{self, Sorted};
use super::recent::{self, folder_key};
use super::song::{self, Facts};
use super::song_row::{self, Place};
use super::thumbs::Thumbs;
use crate::map_scene::background::{Background, Picture};
use crate::map_scene::first_click::FirstClick;
use crate::map_scene::layout::names_width;
use crate::map_scene::paint::Song;
use crate::map_scene::row::Wave;
use crate::map_scene::scene::Scene;
use crate::overview_screen::rows;
use crate::theme::{self, Palette};
use crate::wave::WaveMipmap;
use dawsu_application::mapset_peek::MapState;
use dawsu_application::{Application, HsStarterMode, RecoveryOffer};
use eframe::egui::{self, Rect, pos2, vec2};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// How long a song takes to unfold, in seconds.
const UNFOLD_S: f32 = 0.2;

/// What the list asks of the start screen.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Act {
    Open(PathBuf),
    Create(PathBuf, HsStarterMode),
    /// The dialog for another hitsound difficulty of this folder.
    CreateDialog(PathBuf),
    Restore(String),
    Discard(String),
    /// Find where this recent map or project moved to.
    Locate(PathBuf),
    /// Open or close a group.
    Group(String),
    ClearFilters,
    ChooseFolder,
    UndoRevert,
}

/// A key of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Key {
    Up,
    Down,
    Listen,
    Open,
}

/// What the list shows this frame.
pub(super) struct Cx<'a> {
    pub(super) library: &'a Library,
    pub(super) filters: &'a Filters,
    pub(super) recent: &'a [recent::Song],
    pub(super) recovery: &'a [RecoveryOffer],
    pub(super) recovery_error: Option<&'a str>,
    /// `None`: not chosen yet.
    pub(super) songs_folder: Option<&'a Path>,
    pub(super) busy: bool,
    pub(super) undo_revert: bool,
    pub(super) still: bool,
}

struct Unfolded {
    section: Section,
    folder: PathBuf,
    key: String,
}

#[derive(Default)]
pub(super) struct List {
    open: Option<Unfolded>,
    /// Something was unfolded or folded once, so Recent no longer unfolds by itself.
    chosen: bool,
    /// Play the unfolded song as soon as it can be.
    listen: bool,
    /// The unfolded song's place in the found songs of this search.
    found: Option<(u64, String, Option<usize>)>,
    /// How far down the list is scrolled, and where the unfolded song's top was on the screen.
    scroll: f32,
    open_y: Option<f32>,
    /// The last click that moved the songs. A second one at the same place opens that mapset.
    first_click: Option<FirstClick>,
    /// Put the unfolded song's top there in this frame.
    put: Option<f32>,
    /// Scroll until all of the unfolded song shows.
    reveal: bool,
    /// What the list was made of last frame.
    made_of: Option<(u64, Filters, usize)>,
    textures: rows::State,
    sorted: Sorted,
    /// The unfolded song's title line in the last frame.
    title: Song,
    /// The timing of a new hitsound difficulty.
    timing: Option<PathBuf>,
    background: Background,
    wave: Option<(PathBuf, Wave)>,
    /// The folders on screen in the last frame, the unfolded one first.
    pub(super) folders: Vec<PathBuf>,
    /// Where the unfolded song was drawn in the last frame, and the part of the screen the list has.
    pub(super) open_rect: Option<Rect>,
    pub(super) view: Option<Rect>,
    /// The songs drawn in the last frame, for the smoke tests.
    pub(super) drawn: usize,
}

/// One song by its place in the list.
struct At {
    facts: Facts,
    /// The recent map, its unsaved copy and whether the mapset is there.
    recent: Option<(PathBuf, Option<u64>)>,
    place: Place,
}

fn song_at(app: &Application, cx: &Cx<'_>, section: Section, at: usize) -> Option<At> {
    match section {
        Section::Recent => {
            let song = cx.recent.get(at)?;
            let place = match (song.is_open(), song.checking) {
                (true, _) => Place::Here,
                (false, true) => Place::Checking,
                (false, false) if song.facts.is_project() && !song.missing => Place::Project,
                (false, false) => Place::Moved,
            };
            let mut facts = song.facts.clone();
            facts.keep_there(app.mapset_peek(&facts.folder));
            Some(At { facts, recent: Some((song.map.clone(), song.unsaved)), place })
        }
        Section::Found => {
            let row = cx.library.result.as_ref()?.row(at)?;
            let peek = app.mapset_peek(&row.folder_path());
            let place = if song::is_gone(peek) { Place::Gone } else { Place::Here };
            Some(At { facts: Facts::of(&row, peek), recent: None, place })
        }
    }
}

impl List {
    /// Lets go of every picture, waveform and mesh. The unfolded song and the place stay.
    pub(super) fn leave(&mut self) {
        self.textures = rows::State::default();
        self.sorted = Sorted::default();
        self.background = Background::default();
        self.wave = None;
        self.listen = false;
        self.folders.clear();
    }

    /// The unfolded song's folder.
    #[cfg(test)]
    pub(super) fn open_folder(&self) -> Option<&Path> {
        self.open.as_ref().map(|open| open.folder.as_path())
    }

    /// The picture behind the unfolded song, asked for before the list is drawn: its color tints
    /// the whole screen.
    pub(super) fn picture(&mut self, ctx: &egui::Context, app: &Application, still: bool) -> Picture {
        let peek = self.open.as_ref().and_then(|open| app.mapset_peek(&open.folder));
        let source = song::source(peek, None);
        if self.open.is_some() && source.is_none() && !song::is_gone(peek) {
            // Not read yet: the last picture's color stays for the moment.
            return Picture { texture: None, ..self.background.last() };
        }
        self.background.show(ctx, source.as_deref(), still)
    }

    /// The unfolded song as a picture that can move into the Overview: when `path` is one of its
    /// difficulties and all of them are read.
    pub(super) fn scene(&self, app: &Application, path: &Path) -> Option<Scene> {
        let open = self.open.as_ref().filter(|open| path.parent().is_some_and(|folder| folder_key(folder) == open.key))?;
        let peek = app.mapset_peek(&open.folder).filter(|p| p.progress.state != MapState::Checking && !p.rows.is_empty())?;
        self.open_rect?;
        let unfolded = self.sorted.rows.iter().find(|row| row.path.file_name() == path.file_name()).map(|row| row.path.clone());
        let scene = Scene {
            folder: open.folder.clone(),
            song: self.title.clone(),
            picture: self.background.last(),
            texture: self.background.texture(),
            rows: Arc::clone(&self.sorted.rows),
            stars: self.sorted.stars.clone(),
            main: self.sorted.main.clone(),
            progress: peek.progress.clone(),
            duration: self.title.length_ms,
            kiai: app.listed_song().song.map(|song| song.kiai.clone()).unwrap_or_default(),
            wave: self.wave.as_ref().map(|(_, wave)| wave.clone()),
            unfolded,
            slot: open_song::has_slot(Some(peek)),
            ..Scene::default()
        };
        Some(scene).filter(|scene| scene.duration > 0.0)
    }

    /// Unfolds this mapset at once, wherever it is in the list.
    pub(super) fn show_mapset(&mut self, ctx: &egui::Context, folder: &Path) {
        if self.open.as_ref().is_none_or(|open| open.key != folder_key(folder)) {
            self.choose(ctx, Section::Recent, folder.to_path_buf(), None);
        }
        self.reveal = true;
    }

    fn choose(&mut self, ctx: &egui::Context, section: Section, folder: PathBuf, y: Option<f32>) {
        let key = folder_key(&folder);
        // It unfolds from the height of its row.
        ctx.animate_value_with_time(height_id(&key), 0.0, 0.0);
        self.open = Some(Unfolded { section, folder, key });
        self.timing = None;
        self.put = y;
        self.reveal = true;
        self.chosen = true;
    }

    fn fold(&mut self) {
        self.open = None;
        self.listen = false;
    }

    /// The unfolded song in the list as it is now. One that a search left out of its section is
    /// looked for in the other one.
    fn find(&mut self, cx: &Cx<'_>, recent: &[recent::Song]) -> Option<(Section, usize)> {
        let open = self.open.as_ref()?;
        let in_recent = recent.iter().position(|song| song.is_open() && folder_key(&song.facts.folder) == open.key).map(|at| (Section::Recent, at));
        if open.section == Section::Recent && in_recent.is_some() {
            return in_recent;
        }
        let revision = cx.library.revision;
        if self.found.as_ref().is_none_or(|(r, key, _)| (*r, key) != (revision, &open.key)) {
            let at = cx.library.result.as_ref().and_then(|list| recent::find(list, &open.key));
            self.found = Some((revision, open.key.clone(), at));
        }
        self.found.as_ref().and_then(|(.., at)| *at).map(|at| (Section::Found, at)).or(in_recent)
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut Application,
        thumbs: &mut Thumbs,
        cx: &Cx<'_>,
        key: Option<Key>,
        picture: &Picture,
    ) -> Option<Act> {
        let ctx = ui.ctx().clone();
        let p = theme::palette();
        let view = ui.available_rect_before_wrap();
        self.view = Some(view);
        self.open_rect = None;
        let recent = if cx.filters.is_plain() { cx.recent } else { &[] };
        if !self.chosen
            && let Some(first) = recent.first().filter(|song| !song.checking || song.is_open())
        {
            self.chosen = true;
            if first.is_open() {
                self.choose(&ctx, Section::Recent, first.facts.folder.clone(), None);
            }
        }
        let mut open = self.find(cx, recent);
        let mut act = None;
        // Enter without an unfolded song: the first one unfolds, the next Enter opens it.
        let key = if key == Some(Key::Open) && open.is_none() { Some(Key::Down) } else { key };
        match key {
            Some(Key::Up | Key::Down) => {
                if let Some((section, at)) = step(app, cx, recent.len(), open, key == Some(Key::Down))
                    && let Some(song) = song_at(app, cx, section, at)
                {
                    let y = self.open_y.unwrap_or(0.0).clamp(0.0, (view.height() - ROW_H).max(0.0));
                    self.choose(&ctx, section, song.facts.folder, Some(y));
                    open = Some((section, at));
                }
            }
            Some(Key::Listen) if open.is_some() => app.toggle_listed_song(),
            _ => {}
        }

        // The unfolded song's parts, sized for the difficulties that are read.
        let names_w = names_width(view.width());
        let unfolded = open.and_then(|(section, at)| Some((section, at, song_at(app, cx, section, at)?)));
        let mut extra = 0.0;
        if let Some((.., song)) = &unfolded {
            let peek = app.mapset_peek(&song.facts.folder);
            self.sorted.update(&song.facts, peek, cx.library.revision);
            let l = open_song::place(view.min, view.width(), names_w, self.sorted.rows.len(), open_song::has_slot(peek));
            let whole = l.area.height() + OPEN_GAP - ROW_H;
            let id = height_id(&folder_key(&song.facts.folder));
            extra = ctx.animate_value_with_time(id, whole, if cx.still { 0.0 } else { UNFOLD_S });
        }
        let lines = Lines::new(self.blocks(cx, recent.len()), open.map(|(section, at)| (section, at, extra)));
        let top = open.and_then(|(section, at)| lines.song(section, at)).map(|(top, _)| top);

        // A new search keeps the unfolded song where it is on the screen, or starts at the top.
        let made_of = (cx.library.revision, cx.filters.clone(), recent.len());
        if let Some(before) = self.made_of.replace(made_of.clone()).filter(|before| *before != made_of) {
            match top {
                Some(_) => self.put = self.put.or(self.open_y),
                None if before.1 != made_of.1 => self.scroll_to_top(),
                None => {}
            }
        }
        let mut area = egui::ScrollArea::vertical().id_salt("song-list").auto_shrink(false);
        if let Some(y) = self.put.take() {
            area = area.vertical_scroll_offset(top.map_or(0.0, |top| top - y).max(0.0));
        }
        let second = FirstClick::second(ui, &mut self.first_click);
        let taken = second.is_some();
        let mut drawn = 0;
        let mut folders: Vec<PathBuf> = unfolded.iter().map(|(.., song)| song.facts.folder.clone()).collect();
        area.show_viewport(ui, |ui, viewport| {
            ui.set_width(ui.available_width());
            ui.set_height(lines.height);
            self.scroll = viewport.min.y;
            let y = |line: f32| view.top() + line - viewport.min.y;
            let band = |top: f32, h: f32| Rect::from_min_size(pos2(view.left(), y(top)), vec2(view.width(), h));
            for (i, (top, block, rows)) in lines.visible(viewport.min.y, viewport.max.y).enumerate() {
                match block {
                    Block::Heading(section) => {
                        // The first heading has what belongs to the whole list.
                        let first = i == 0 && top == 0.0;
                        act = heading(ui, band(top, HEADING_H), *section, cx, first, &p).or(act.take());
                    }
                    Block::Group(at) => act = group(ui, band(top, HEADING_H), *at, cx, &p).or(act.take()),
                    Block::Message(message) => act = say(ui, band(top, lines.block_height(top)), *message, cx, &p).or(act.take()),
                    Block::Songs { section, .. } => {
                        for at in rows {
                            let Some((top, h)) = lines.song(*section, at) else { continue };
                            drawn += 1;
                            let rect = band(top, h);
                            if open == Some((*section, at)) {
                                if let Some((.., song)) = &unfolded {
                                    act = self.unfolded(ui, app, thumbs, cx, song, rect, picture, taken, &p).or(act.take());
                                }
                                continue;
                            }
                            let Some(song) = song_at(app, cx, *section, at) else { continue };
                            if song.place == Place::Here || song.place == Place::Gone {
                                folders.push(song.facts.folder.clone());
                            }
                            act = self.closed(ui, app, thumbs, cx, (*section, song), rect, y(0.0), taken, &p).or(act.take());
                        }
                    }
                }
            }
            if self.reveal
                && let Some((top, h)) = open.and_then(|(section, at)| lines.song(section, at))
            {
                ui.scroll_to_rect_animation(band(top, h - OPEN_GAP), None, egui::style::ScrollAnimation::none());
            }
        });
        let moving = extra > 0.0 && unfolded.as_ref().is_some_and(|(.., song)| self.is_unfolding(app, song, view, names_w, extra));
        self.reveal &= moving;
        self.open_y = top.map(|top| top - self.scroll).filter(|y| (-ROW_H..view.height()).contains(y));
        self.drawn = drawn;
        if key == Some(Key::Open)
            && let Some((.., song)) = &unfolded
            && !cx.busy
        {
            act = opens(app, song).map(Act::Open).or(act);
        }
        if let Some(FirstClick { path: folder, .. }) = second {
            // Nothing that slid under the pointer takes this click.
            act = self.song(app, cx, recent.len(), &folder).filter(|_| !cx.busy).and_then(|song| opens(app, &song)).map(Act::Open);
        }
        self.sound(app, unfolded.as_ref().map(|(.., song)| song));
        if self.folders != folders {
            self.textures.keep(|path| folders.iter().any(|folder| path.starts_with(folder)));
            self.folders = folders;
        }
        act
    }

    /// The song in `folder`, in Recent (its first `recent` songs) or in the found ones.
    fn song(&self, app: &Application, cx: &Cx<'_>, recent: usize, folder: &Path) -> Option<At> {
        let key = folder_key(folder);
        let in_recent = cx.recent[..recent].iter().position(|song| folder_key(&song.facts.folder) == key).map(|at| (Section::Recent, at));
        let found = || recent::find(cx.library.result.as_ref()?, &key).map(|at| (Section::Found, at));
        in_recent.or_else(found).and_then(|(section, at)| song_at(app, cx, section, at))
    }

    fn scroll_to_top(&mut self) {
        self.put = Some(0.0);
    }

    fn is_unfolding(&self, app: &Application, song: &At, view: Rect, names_w: f32, extra: f32) -> bool {
        let peek = app.mapset_peek(&song.facts.folder);
        let l = open_song::place(view.min, view.width(), names_w, self.sorted.rows.len(), open_song::has_slot(peek));
        let read = peek.is_some_and(|peek| peek.progress.state != MapState::Checking);
        !read || extra + 0.5 < l.area.height() + OPEN_GAP - ROW_H
    }

    /// What stands in the list, from top to bottom.
    fn blocks(&self, cx: &Cx<'_>, recent: usize) -> Vec<Block> {
        let mut blocks = Vec::new();
        if cx.recovery_error.is_some() {
            blocks.push(Block::Message(Message::RecoveryError));
        }
        if recent == 0 && cx.songs_folder.is_none() {
            blocks.push(Block::Message(Message::Welcome));
            return blocks;
        }
        if recent > 0 {
            blocks.extend([Block::Heading(Section::Recent), Block::Songs { section: Section::Recent, count: recent }]);
        }
        blocks.push(Block::Heading(Section::Found));
        let message = |message| [Block::Message(message)];
        match &cx.library.result {
            _ if cx.songs_folder.is_none() => blocks.extend(message(Message::NoFolder)),
            _ if cx.library.error.is_some() => blocks.extend(message(Message::FolderError)),
            None => blocks.extend(message(Message::Reading)),
            Some(list) if list.is_empty() && list.groups.is_empty() => blocks.extend(message(Message::Nothing)),
            Some(list) if list.groups.is_empty() => blocks.push(Block::Songs { section: Section::Found, count: list.len() }),
            Some(list) => {
                for (i, group) in list.groups.iter().enumerate() {
                    blocks.push(Block::Group(i));
                    if list.open_group.as_ref() == Some(&group.title) {
                        blocks.push(Block::Songs { section: Section::Found, count: list.len() });
                    }
                }
            }
        }
        blocks
    }

    #[expect(clippy::too_many_arguments, reason = "one row of one frame")]
    fn closed(
        &mut self,
        ui: &egui::Ui,
        app: &Application,
        thumbs: &mut Thumbs,
        cx: &Cx<'_>,
        (section, song): (Section, At),
        rect: Rect,
        list_top: f32,
        taken: bool,
        p: &Palette,
    ) -> Option<Act> {
        let peek = app.mapset_peek(&song.facts.folder);
        let unsaved = song.recent.as_ref().and_then(|(_, unsaved)| *unsaved);
        let row = song_row::Row {
            facts: &song.facts,
            recent: section == Section::Recent,
            peek,
            thumb: thumb(thumbs, &song, peek),
            unsaved: unsaved.map(|at| format!("Unsaved copy from {}", recent::ago(at, super::now_ms()))),
            place: song.place,
            busy: cx.busy,
            names_w: names_width(rect.width()),
        };
        let click = song_row::show(ui, &mut self.textures, rect, &row, p).filter(|_| !taken)?;
        match click {
            song_row::Click::Unfold | song_row::Click::Listen => {
                // It stays where it was clicked, also when a song above it folds up.
                let y = rect.top() - list_top - self.scroll;
                let at = ui.input(|i| i.pointer.interact_pos());
                // A double-click on Listen listens; it opens nothing.
                let opens = if click == song_row::Click::Listen { PathBuf::new() } else { song.facts.folder.clone() };
                self.first_click = at.map(|at| FirstClick::new(ui, opens, at, None));
                self.choose(ui.ctx(), section, song.facts.folder.clone(), Some(y));
                self.listen = click == song_row::Click::Listen;
                None
            }
            song_row::Click::Open => opens(app, &song).map(Act::Open),
            song_row::Click::Locate => song.recent.map(|(map, _)| Act::Locate(map)),
        }
    }

    #[expect(clippy::too_many_arguments, reason = "the open song of one frame")]
    fn unfolded(
        &mut self,
        ui: &mut egui::Ui,
        app: &mut Application,
        thumbs: &mut Thumbs,
        cx: &Cx<'_>,
        song: &At,
        rect: Rect,
        picture: &Picture,
        taken: bool,
        p: &Palette,
    ) -> Option<Act> {
        let folder = song.facts.folder.clone();
        let source = song::source(app.mapset_peek(&folder), opens(app, song).as_deref());
        self.read_wave(app, source.as_deref());
        let peek = app.mapset_peek(&folder);
        // The small picture stands in until the large one is there.
        let small = thumb(thumbs, song, peek).filter(|_| picture.shown < 1.0);
        let picture = small.map_or(*picture, |(id, [w, h])| Picture { texture: Some((id, vec2(w as f32, h as f32))), shown: 1.0, ..*picture });
        let recovery: Vec<RecoveryOffer> =
            cx.recovery.iter().filter(|o| o.source.parent().is_some_and(|f| folder_key(f) == folder_key(&folder))).cloned().collect();
        let l = open_song::place(rect.min, rect.width(), names_width(rect.width()), self.sorted.rows.len(), open_song::has_slot(peek));
        self.open_rect = Some(l.area);
        let open = open_song::Open {
            facts: &song.facts,
            peek,
            picture: &picture,
            sound: app.listed_song(),
            wave: self.wave.as_ref().map(|(_, wave)| wave),
            recovery: &recovery,
            to_open: opens(app, song),
            busy: cx.busy,
            names_w: l.names_w,
        };
        self.title = open_song::title(&open);
        let mut part = ui.new_child(egui::UiBuilder::new().id_salt("unfolded-song").max_rect(rect));
        part.set_clip_rect(Rect::from_min_max(rect.min, rect.max - vec2(0.0, OPEN_GAP)).intersect(ui.clip_rect()));
        let click = open_song::show(&mut part, &mut self.textures, &l, &open, &self.sorted, &mut self.timing, p).filter(|_| !taken)?;
        match click {
            open_song::Click::Open(path) => return Some(Act::Open(path)),
            open_song::Click::Create(reference, starter) => return Some(Act::Create(reference, starter)),
            open_song::Click::CreateDialog => return Some(Act::CreateDialog(folder)),
            open_song::Click::Restore(id) => return Some(Act::Restore(id)),
            open_song::Click::Discard(id) => return Some(Act::Discard(id)),
            open_song::Click::Listen => {
                self.listen = false;
                app.toggle_listed_song();
            }
            open_song::Click::ListenFrom(ms) => app.play_listed_song(ms),
            open_song::Click::Close => {
                let at = ui.input(|i| i.pointer.interact_pos());
                self.first_click = at.map(|at| FirstClick::new(ui, folder, at, None));
                self.fold();
            }
        }
        None
    }

    /// The song's waveform, made once for each song that was read.
    fn read_wave(&mut self, app: &Application, source: Option<&Path>) {
        let Some((source, song)) = source.zip(app.listed_song().song) else {
            self.wave = None;
            return;
        };
        if self.wave.as_ref().is_none_or(|(of, wave)| of != source || !Arc::ptr_eq(&wave.bins, &song.bins)) {
            let mut shape = WaveMipmap::build(&song.bins);
            shape.refine_attacks(&song.levels);
            let wave = Wave { bins: Arc::clone(&song.bins), levels: Some(Arc::clone(&song.levels)), shape: Arc::new(shape) };
            self.wave = Some((source.to_path_buf(), wave));
        }
    }

    /// Reads the unfolded song's sound, and plays it when Listen asked for that.
    fn sound(&mut self, app: &mut Application, song: Option<&At>) {
        let Some(song) = song.filter(|_| self.open.is_some()) else {
            app.show_listed_song(None);
            return;
        };
        let peek = app.mapset_peek(&song.facts.folder);
        match song::source(peek, opens(app, song).as_deref()) {
            Some(source) => app.show_listed_song(Some(&source)),
            // The last song plays on for the moment it takes to read the folder.
            None if peek.is_none_or(|p| p.progress.state == MapState::Checking) => return,
            None => app.show_listed_song(None),
        }
        if std::mem::take(&mut self.listen) && !app.listed_song().listening {
            app.toggle_listed_song();
        }
    }
}

fn height_id(key: &str) -> egui::Id {
    egui::Id::unique(("unfolded-song-height", key))
}

fn thumb(thumbs: &mut Thumbs, song: &At, peek: Option<&dawsu_application::mapset_peek::MapsetPeek>) -> Option<(egui::TextureId, [usize; 2])> {
    let known = song.facts.difficulties.first().map(|d| d.path.as_path());
    let map = known.or_else(|| song.recent.as_ref().map(|(map, _)| map.as_path())).or_else(|| peek?.rows.first().map(|row| row.path.as_path()))?;
    thumbs.get(&song.facts.folder.to_string_lossy(), &map.to_string_lossy())
}

/// What "Open mapset" opens: in Recent the map you had open there, else the hitsound difficulty.
fn opens(app: &Application, song: &At) -> Option<PathBuf> {
    let peek = app.mapset_peek(&song.facts.folder);
    let last = song.recent.as_ref().map(|(map, _)| map).filter(|map| song::is_there(peek, map));
    last.cloned().or_else(|| song::to_open(&song.facts, peek))
}

/// The next or the previous song that can be unfolded. Nothing unfolded: the first one.
fn step(app: &Application, cx: &Cx<'_>, recent: usize, open: Option<(Section, usize)>, down: bool) -> Option<(Section, usize)> {
    let found = cx.library.result.as_ref().map_or(0, |list| list.len());
    let place = |i: usize| if i < recent { (Section::Recent, i) } else { (Section::Found, i - recent) };
    let mut at = open.map(|(section, i)| if section == Section::Recent { i } else { i + recent });
    loop {
        let next = match at {
            None => 0,
            Some(i) if down => i + 1,
            Some(i) => i.checked_sub(1)?,
        };
        if next >= recent + found {
            return None;
        }
        let (section, i) = place(next);
        if song_at(app, cx, section, i).is_some_and(|song| song.place == Place::Here) {
            return Some((section, i));
        }
        at = Some(next);
    }
}
