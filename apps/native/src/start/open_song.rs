//! The open song of the list: its picture and actions, and every difficulty on one timeline. It is
//! `map_scene::layout` at `q` 0; opening the mapset zooms the same picture to the Overview.

use super::song::{self, Facts};
use crate::map_scene::background::Picture;
use crate::map_scene::layout::{self, Inputs, Layout, RowIn};
use crate::map_scene::paint::{self, INSET, Length, Song};
use crate::map_scene::row::{self, Wave};
use crate::map_scene::time_ruler;
use crate::overview_screen::button::{Button, Style};
use crate::overview_screen::rows::{self, status_note};
use crate::overview_screen::screen;
use crate::overview_screen::view::{Mapping, View};
use crate::theme::{self, Palette};
use dawsu_application::mapset_overview::{DiffSummary, RowStatus};
use dawsu_application::mapset_peek::{MapState, MapsetPeek};
use dawsu_application::song_listen::ListedSongView;
use dawsu_application::{HsStarterMode, RecoveryOffer};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, pos2, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The picture with the title and the actions.
pub(crate) const PICTURE_H: f32 = 158.0;
/// The empty Hitsounds row of a mapset without hitsounds.
pub(crate) const SLOT_H: f32 = 108.0;

/// What a click in the open song asks.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Click {
    Open(PathBuf),
    Listen,
    /// Plays from this time.
    ListenFrom(f64),
    /// A new hitsound difficulty timed from this one.
    Create(PathBuf, HsStarterMode),
    /// The dialog for a new hitsound difficulty next to the one there is.
    CreateDialog,
    Restore(String),
    Discard(String),
    /// Folds the song up.
    Close,
}

pub(super) struct Open<'a> {
    pub(super) facts: &'a Facts,
    pub(super) peek: Option<&'a MapsetPeek>,
    pub(super) picture: &'a Picture,
    pub(super) sound: ListedSongView<'a>,
    pub(super) wave: Option<&'a Wave>,
    pub(super) recovery: &'a [RecoveryOffer],
    /// What "Open mapset" opens.
    pub(super) to_open: Option<PathBuf>,
    pub(super) busy: bool,
    pub(super) names_w: f32,
}

/// The difficulties in screen order and their stars, made again when the folder's rows change.
#[derive(Default)]
pub(super) struct Sorted {
    of: Option<(PathBuf, u64, u64)>,
    pub(super) rows: Arc<Vec<DiffSummary>>,
    pub(super) stars: HashMap<PathBuf, Option<f64>>,
    pub(super) main: Option<PathBuf>,
}

impl Sorted {
    /// `library` is the revision of the search the facts came from.
    pub(super) fn update(&mut self, facts: &Facts, peek: Option<&MapsetPeek>, library: u64) {
        let of = (facts.folder.clone(), peek.map_or(0, |p| p.revision), library);
        if self.of.as_ref() == Some(&of) {
            return;
        }
        let rows = peek.map_or(&[][..], |p| &p.rows[..]);
        self.stars = facts.stars(rows);
        self.rows = Arc::new(song::ordered(rows, &self.stars));
        self.main = song::main_difficulty(rows);
        self.of = Some(of);
    }
}

/// No difficulty is named for hitsounds: the open song has an empty row to start one.
pub(super) fn has_slot(peek: Option<&MapsetPeek>) -> bool {
    peek.is_some_and(|p| {
        p.progress.state == MapState::NoHitsounds
            && p.rows.iter().any(|row| row.status == RowStatus::Ready)
            && !p.rows.iter().any(|row| super::is_hitsound_version(&row.version))
    })
}

/// Where everything of the open song sits, its top left corner at `min`.
pub(super) fn place(min: egui::Pos2, width: f32, names_w: f32, rows: usize, slot: bool) -> Layout {
    let rows = vec![RowIn::default(); rows];
    let input = |h: f32| {
        let list = Rect::from_min_size(min, vec2(width, h));
        let slot_h = if slot { SLOT_H } else { 0.0 };
        let sizes = Inputs {
            list,
            overview: list,
            names_w: [names_w; 2],
            list_picture_h: PICTURE_H,
            rows: &rows,
            row_height: None,
            sections_h: 0.0,
            strip: 0.0,
            side_w: 0.0,
            slot_h,
        };
        layout::layout(0.0, &sizes)
    };
    let l = input(0.0);
    input(l.song.bottom() - min.y + l.slot.height() + l.rows_h)
}

pub(super) fn show(
    ui: &mut egui::Ui,
    tex: &mut rows::State,
    l: &Layout,
    song: &Open<'_>,
    sorted: &Sorted,
    timing: &mut Option<PathBuf>,
    p: &Palette,
) -> Option<Click> {
    let painter = ui.painter().clone();
    painter.rect_filled(l.area, 0.0, p.canvas);
    // Not a button: a click on nothing must not reach the list under it.
    let _ = ui.interact(l.area, egui::Id::unique("open-song"), Sense::hover());
    let mut click = picture(ui, l, song, p);
    let length = length(song).ms;
    let time_left = l.time_left();
    let m = View::default().mapping(time_left, l.ruler.right() - time_left, length);
    let ruler = Rect::from_min_max(pos2(time_left, l.ruler.top()), l.ruler.max);
    painter.rect_filled(l.ruler, 0.0, p.ruler);
    time_ruler::paint(&painter, ruler, &m, song.sound.song.map_or(&[][..], |s| &s.kiai), p);
    let count = match (sorted.rows.len(), song.peek.is_none_or(|peek| peek.progress.state == MapState::Checking)) {
        (0, true) => "Reading difficulties…".to_string(),
        (0, false) => "No difficulties could be read".to_string(),
        (1, _) => "1 difficulty".to_string(),
        (n, _) => format!("{n} difficulties"),
    };
    painter.text(pos2(l.ruler.left() + INSET, l.ruler.center().y), Align2::LEFT_CENTER, count, theme::semibold(13.0), p.text);
    click = song_row(ui, l, song, &m, p).or(click);
    if l.slot.height() > 1.0 {
        click = slot(ui, l.slot, song, sorted, timing, p).or(click);
    }
    for (i, diff) in sorted.rows.iter().enumerate() {
        let rect = l.row(i, 0.0);
        if ui.is_rect_visible(rect) {
            click = difficulty(ui, tex, rect, song, sorted, diff, &m, p).or(click);
        }
    }
    // Over the rows: where the hitsounds stop, and the playhead while listening.
    let lanes = Rect::from_min_max(pos2(time_left, l.song.top()), pos2(l.song.right(), l.rows_view.top() + l.rows_h));
    if let Some(ms) = song.peek.filter(|p| p.progress.state == MapState::Unfinished).and_then(|p| p.progress.last_hitsound_ms).filter(|_| m.valid()) {
        screen::stopped_flag(ui, ruler, lanes, m.x_of(ms), p);
    }
    if let Some(ms) = song.sound.position_ms.filter(|_| m.valid()) {
        let x = m.x_of(ms);
        painter.vline(x, ruler.top()..=lanes.bottom(), Stroke::new(1.5, p.text));
        let tip = vec![pos2(x - 6.0, ruler.top()), pos2(x + 6.0, ruler.top()), pos2(x, ruler.top() + 8.0)];
        painter.add(egui::Shape::convex_polygon(tip, p.text, Stroke::NONE));
    }
    click
}

/// The title line of the open song.
pub(super) fn title(song: &Open<'_>) -> Song {
    let facts = song.facts;
    let read = || song.peek.and_then(|p| p.rows.iter().map(|row| row.creator.trim()).find(|c| !c.is_empty())).unwrap_or_default().to_owned();
    Song {
        title: facts.title.clone(),
        artist: facts.artist.clone(),
        creator: if facts.creator.is_empty() { read() } else { facts.creator.clone() },
        bpm: facts.bpm.map_or_else(String::new, |bpm| format!("{bpm:.0} BPM")),
        length: length(song),
    }
}

fn length(song: &Open<'_>) -> Length {
    let read = song.sound.song.map(|s| Length { ms: s.duration_ms, guessed: false });
    read.unwrap_or_else(|| Length { ms: song.facts.length(song.peek).unwrap_or(0.0), guessed: true })
}

fn picture(ui: &egui::Ui, l: &Layout, song: &Open<'_>, p: &Palette) -> Option<Click> {
    let facts = song.facts;
    let painter = ui.painter_at(l.picture);
    paint::picture(&painter, l.picture, song.picture, p);
    // A click on the picture folds the song up; the buttons are over it.
    let fold = ui.interact(l.picture, egui::Id::unique("open-song-picture"), Sense::CLICK);
    fold.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Close song: {}", facts.title)));
    let mut click = fold.clicked().then_some(Click::Close);
    let y = paint::song_title(&painter, l.picture, &title(song), p) + 14.0;
    let mut x = l.picture.left() + INSET;
    let mut place = |id: &str, button: Button<'_>, tip: &str| {
        let response = button.show(ui, egui::Id::unique(("open-song-action", id)), pos2(x, y), p);
        x = response.rect.right() + GAP;
        response.on_hover_text(tip).clicked()
    };
    let enabled = !song.busy;
    let named = song.to_open.as_deref().map(difficulty_name).unwrap_or_default();
    let tip = if song.to_open.is_some() { format!("Opens {named} (Enter)") } else { "No difficulty dawsu! can open".to_string() };
    if place("open", Button { style: Style::Primary, enabled: enabled && song.to_open.is_some(), ..Button::new(OPEN) }, &tip)
        && let Some(path) = &song.to_open
    {
        click = Some(Click::Open(path.clone()));
    }
    let (text, style) = if song.sound.listening { ("Stop", Style::On) } else { ("Listen", Style::Plain) };
    let tip = song.sound.error.unwrap_or("Plays the song from its preview point (Space)");
    if place("listen", Button { icon: Some("Volume2"), style, enabled: song.sound.error.is_none(), ..Button::new(text) }, tip) {
        click = Some(Click::Listen);
    }
    let read = song.peek.is_some_and(|p| p.progress.state != MapState::Checking && p.rows.iter().any(|r| r.status == RowStatus::Ready));
    if read && !has_slot(song.peek) && place("create", Button { enabled, ..Button::new(CREATE) }, "Starts another [Hitsounds] difficulty for this mapset") {
        click = Some(Click::CreateDialog);
    }
    // The unsaved copies, each a pair of buttons: they go on under the first line where it ends.
    let names = copy_names(song.recovery, super::now_ms());
    let pairs: Vec<(Button<'_>, Button<'_>)> = names
        .iter()
        .map(|(restore, discard)| (Button { enabled, ..Button::new(restore) }, Button { enabled, label: Some(discard), ..Button::new("Discard") }))
        .collect();
    let widths: Vec<f32> = pairs.iter().map(|(restore, discard)| restore.width(ui) + GAP + discard.width(ui)).collect();
    let left = l.picture.left() + INSET;
    let right = l.picture.right() - INSET;
    let (mut places, mut hidden) = in_two_lines(&widths, x, left, [right, right]);
    if hidden > 0 {
        // The second line leaves room for how many more there are.
        (places, hidden) = in_two_lines(&widths, x, left, [right, right - MORE_W]);
    }
    for ((offer, (restore, discard)), (x, line)) in song.recovery.iter().zip(&pairs).zip(places) {
        let at = pos2(x, y + line as f32 * (theme::BUTTON_H + GAP));
        let tip = format!("dawsu! closed with unsaved changes. This copy is from {}.", super::created_text(offer.created_ms));
        let response = restore.show(ui, egui::Id::unique(("open-song-restore", &offer.id)), at, p);
        let next = response.rect.right_top() + vec2(GAP, 0.0);
        if response.on_hover_text(tip).clicked() {
            click = Some(Click::Restore(offer.id.clone()));
        }
        let response = discard.show(ui, egui::Id::unique(("open-song-discard", &offer.id)), next, p);
        if response.on_hover_text("Moves this copy to the recovery archive folder").clicked() {
            click = Some(Click::Discard(offer.id.clone()));
        }
    }
    if hidden > 0 {
        let at = l.picture.right_bottom() - vec2(INSET, 8.0);
        painter.text(at, Align2::RIGHT_BOTTOM, format!("{hidden} more unsaved copies"), FontId::proportional(12.0), p.text);
    }
    click
}

/// The space between two buttons.
const GAP: f32 = 8.0;
/// The room for "12 more unsaved copies".
const MORE_W: f32 = 160.0;

/// "Restore [Hard]" and what a screen reader calls its Discard. Two copies of one difficulty get
/// their age too.
fn copy_names(copies: &[RecoveryOffer], now_ms: u64) -> Vec<(String, String)> {
    let name = |copy: &RecoveryOffer| {
        let twice = copies.iter().filter(|other| other.difficulty == copy.difficulty).count() > 1;
        let age = if twice { format!(", {}", super::recent::ago(copy.created_ms, now_ms)) } else { String::new() };
        let discard = if copies.len() > 1 { format!("Discard [{}]{age}", copy.difficulty) } else { "Discard".into() };
        (format!("Restore [{}]{age}", copy.difficulty), discard)
    };
    copies.iter().map(name).collect()
}

/// Where parts of these widths go: from `first`, then on a second line from `left`; `right` is
/// where each line ends. Returns the left edge and the line of each one that fits, and how many do
/// not.
fn in_two_lines(widths: &[f32], first: f32, left: f32, right: [f32; 2]) -> (Vec<(f32, usize)>, usize) {
    let (mut x, mut line) = (first, 0);
    let mut out = Vec::new();
    for w in widths {
        if x + w > right[0] && line == 0 {
            (x, line) = (left, 1);
        }
        if x + w > right[line] {
            break;
        }
        out.push((x, line));
        x += w + GAP;
    }
    let hidden = widths.len() - out.len();
    (out, hidden)
}

/// The main button.
pub(crate) const OPEN: &str = "Open mapset";
/// The dialog for a new hitsound difficulty; the Map menu has the same name for it.
pub(super) const CREATE: &str = "New hitsound difficulty…";

/// "[Hard]" of "Artist - Title (Mapper) [Hard].osu".
fn difficulty_name(path: &Path) -> String {
    let (name, difficulty) = super::recent_map_name(&path.to_string_lossy());
    if difficulty.is_empty() { name } else { difficulty }
}

/// The song's waveform; a click plays from there.
fn song_row(ui: &egui::Ui, l: &Layout, song: &Open<'_>, m: &Mapping, p: &Palette) -> Option<Click> {
    let lane = Rect::from_min_max(pos2(l.time_left(), l.song.top()), l.song.max);
    row::song(ui, ui.painter(), l.song, l.names_w, m, song.wave, p);
    if song.wave.is_none() {
        let text = song.sound.error.unwrap_or(if song.sound.loading { "Reading the song…" } else { "" });
        ui.painter_at(lane).text(pos2(lane.left() + 12.0, lane.center().y), Align2::LEFT_CENTER, text, FontId::proportional(12.0), p.muted);
    }
    song.sound.song.filter(|_| m.valid())?;
    // From the ruler down to the waveform.
    let area = Rect::from_min_max(pos2(lane.left(), l.ruler.top()), lane.max);
    let response = ui.interact(area, egui::Id::unique("open-song-time"), Sense::CLICK);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Play from here"));
    let at = response.interact_pointer_pos().filter(|_| response.clicked());
    response.on_hover_text("Click to listen from here");
    at.map(|at| Click::ListenFrom(m.ms_at(at.x)))
}

/// One difficulty; a click opens it.
#[expect(clippy::too_many_arguments, reason = "one row of one frame")]
fn difficulty(
    ui: &egui::Ui,
    tex: &mut rows::State,
    rect: Rect,
    song: &Open<'_>,
    sorted: &Sorted,
    diff: &DiffSummary,
    m: &Mapping,
    p: &Palette,
) -> Option<Click> {
    let ready = diff.status == RowStatus::Ready;
    let can_open = ready && !song.busy;
    let response = ui.interact(rect, egui::Id::unique(("open-song-row", &diff.path)), if can_open { Sense::CLICK } else { Sense::hover() });
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can_open, format!("Open [{}]", diff.version)));
    let look = row::Row {
        diff,
        stars: sorted.stars.get(&diff.path).copied().flatten(),
        main: sorted.main.as_ref() == Some(&diff.path),
        note: song.peek.and_then(|peek| row::stopped_note(&peek.progress, diff, p)),
        detail: "",
        open: 0.0,
        snap: true,
        pixels_per_point: ui.ctx().pixels_per_point(),
    };
    let places = row::paint(ui.painter(), tex, rect, song.names_w, m, &look, p);
    if can_open && response.hovered() {
        ui.painter().rect_filled(rect, 0.0, p.text.gamma_multiply(0.05));
    }
    let no_stars = look.stars.is_none() && places.badge.zip(response.hover_pos()).is_some_and(|(badge, at)| badge.contains(at));
    let tip = if no_stars && ready {
        paint::no_stars(song.facts.lists(&diff.path)).to_string()
    } else if ready {
        format!("Open [{}]", diff.version)
    } else {
        format!("{} can't be opened: {}", diff.version, status_note(&diff.status))
    };
    response.on_hover_text(tip).clicked().then(|| Click::Open(diff.path.clone()))
}

/// The three ways to start hitsounds, each with its hover text.
pub(super) const STARTERS: [(HsStarterMode, &str, &str); 3] = [
    (HsStarterMode::CustomOnly, "Custom samples only", "Starts with 0 lanes. Add your own .wav files or drop them onto the timeline."),
    (HsStarterMode::Default12, "12 osu! default lanes", "Starts with osu!'s 12 default skin sounds in Drum Map order."),
    (HsStarterMode::Vst3Kit, "Drum VST3 kit", "Blank [Hitsounds] diff ready for a drum plugin like GGD P5. Auto-builds the full kit map."),
];

/// What a click on a starter does. It names the first free difficulty name; the worker that writes the
/// file looks again, so the name can still go up.
pub(super) fn creates<'a>(versions: impl Iterator<Item = &'a str> + Clone, folder: &Path) -> String {
    let base = dawsu_hitsounding::generate::HITSOUNDS_VERSION;
    let names = std::iter::once(base.to_string()).chain((2..).map(|n| format!("{base} {n}")));
    let free = |name: &String| !versions.clone().any(|v| v.trim().eq_ignore_ascii_case(name));
    let name = names.into_iter().find(free).unwrap_or_default();
    let folder = folder.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    format!("A click creates [{name}] in \"{folder}\" right away, or the next free number if that name is taken.")
}

/// The empty Hitsounds row: how to start them, and which difficulty gives the timing.
fn slot(ui: &mut egui::Ui, rect: Rect, song: &Open<'_>, sorted: &Sorted, timing: &mut Option<PathBuf>, p: &Palette) -> Option<Click> {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, p.panel);
    painter.rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 1.0), vec2(4.0, rect.height() - 2.0)), theme::RADIUS_MARK, p.warning);
    paint::diamond(&painter, pos2(rect.left() + INSET + 6.0, rect.top() + 26.0), 5.5, Color32::TRANSPARENT, Stroke::new(1.3, p.warning));
    painter.text(pos2(rect.left() + INSET + 20.0, rect.top() + 26.0), Align2::LEFT_CENTER, "Hitsounds", theme::semibold(14.0), p.text);
    painter.text(pos2(rect.left() + INSET + 20.0, rect.top() + 44.0), Align2::LEFT_CENTER, "None yet. Start with:", FontId::proportional(12.0), p.muted);
    let choices: Vec<&DiffSummary> = sorted.rows.iter().filter(|row| row.status == RowStatus::Ready).collect();
    if !timing.as_ref().is_some_and(|t| choices.iter().any(|row| &row.path == t)) {
        *timing = choices.first().map(|row| row.path.clone());
    }
    let mut click = None;
    let mut x = rect.left() + song.names_w;
    let line = Rect::from_min_max(pos2(x, rect.top() + 9.0), pos2(rect.right() - 12.0, rect.top() + 25.0));
    let words = creates(sorted.rows.iter().map(|row| row.version.as_str()), &song.facts.folder);
    let label = egui::Label::new(egui::RichText::new(words).size(12.0).color(p.secondary)).truncate().selectable(false);
    let mut words_ui = ui.new_child(egui::UiBuilder::new().id_salt("open-song-creates").max_rect(line));
    words_ui.add(label).on_hover_text(dawsu_foundation::display_path(&song.facts.folder));
    let y = line.bottom() + 8.0;
    for (mode, text, tip) in STARTERS {
        let button = Button { enabled: !song.busy && timing.is_some(), ..Button::new(text) };
        let response = button.show(ui, egui::Id::unique(("open-song-starter", text)), pos2(x, y), p);
        x = response.rect.right() + 8.0;
        if response.on_hover_text(tip).clicked()
            && let Some(reference) = timing.clone()
        {
            click = Some(Click::Create(reference, mode));
        }
    }
    if choices.len() > 1 {
        let area = Rect::from_min_max(pos2(rect.left() + song.names_w, y + 36.0), rect.max - vec2(12.0, 0.0));
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt("open-song-timing").max_rect(area));
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Timing from").size(12.0).color(p.muted));
            let shown = choices.iter().find(|row| Some(&row.path) == timing.as_ref()).map_or("", |row| row.version.as_str());
            crate::controls::combo("open-song-timing").width(180.0).truncate().selected_text(shown).show_ui(ui, |ui| {
                for row in &choices {
                    if ui.selectable_label(Some(&row.path) == timing.as_ref(), &row.version).clicked() {
                        *timing = Some(row.path.clone());
                    }
                }
            });
        });
    }
    click
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsaved_copies_go_on_in_a_second_line_and_the_rest_is_counted() {
        let widths = [200.0; 6];
        let (places, hidden) = in_two_lines(&widths, 390.0, 20.0, [1004.0; 2]);
        assert_eq!(places, [(390.0, 0), (598.0, 0), (20.0, 1), (228.0, 1), (436.0, 1), (644.0, 1)]);
        assert_eq!(hidden, 0);
        let (places, hidden) = in_two_lines(&widths, 390.0, 20.0, [600.0; 2]);
        assert_eq!((places, hidden), (vec![(390.0, 0), (20.0, 1), (228.0, 1)], 3));
        let (places, hidden) = in_two_lines(&widths, 390.0, 20.0, [600.0, 400.0]);
        assert_eq!((places, hidden), (vec![(390.0, 0), (20.0, 1)], 4), "room for the count at the end of the second line");
        assert_eq!(in_two_lines(&[], 390.0, 20.0, [600.0; 2]), (vec![], 0));
    }

    #[test]
    fn copies_of_one_difficulty_say_how_old_they_are() {
        let copy = |difficulty: &str, created_ms: u64| RecoveryOffer {
            id: format!("copy-{created_ms}"),
            mapset: "Song".into(),
            difficulty: difficulty.into(),
            created_ms,
            source: "C:/Songs/A/map.osu".into(),
        };
        let now = 10_000_000;
        assert_eq!(copy_names(&[copy("Hard", now)], now), [("Restore [Hard]".to_string(), "Discard".to_string())]);
        let names = copy_names(&[copy("Hard", now - 120_000), copy("Easy", now), copy("Hard", now - 7_200_000)], now);
        let restore: Vec<&str> = names.iter().map(|(restore, _)| restore.as_str()).collect();
        assert_eq!(restore, ["Restore [Hard], 2 minutes ago", "Restore [Easy]", "Restore [Hard], 2 hours ago"]);
        assert_eq!(names[2].1, "Discard [Hard], 2 hours ago");
    }
}
