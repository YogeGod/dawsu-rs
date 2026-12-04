//! Mapset overview (P3-02 S2): a read-only panel above the editor with a Song row (waveform, red
//! lines, kiai) and one row per difficulty, its hits drawn as volume-colored diamonds. The rows
//! come from `Application::mapset_overview` (built off-thread); this module only draws them.
//!
//! Each row is one baked texture (`egui::TextureHandle`), uploaded again only when its key changes
//! (plan § 8.1 M2, M7), so a frame draws one textured quad per row. No click behavior yet (S3).

use dawsu_application::Application;
use dawsu_application::WaveBin;
use dawsu_application::desktop_services::SongsIndexCache;
use dawsu_application::mapset_overview::{DiffSummary, RowStatus, SongLane, Tier, rounded_stars, sr_tier};
use eframe::egui::{self, Color32, ColorImage, Rect, Sense, TextureHandle, TextureId, TextureOptions, pos2, vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// Texture width in columns (plan § 7.5: raise to 4096 here if 2048 looks soft).
pub(crate) const TEX_W: usize = 2048;
/// Difficulty row texture height.
pub(crate) const ROW_TEX_H: usize = 24;
const SONG_TEX_H: usize = 28;
const SONG_H: f32 = 28.0;
const DIFF_H: f32 = 24.0;
/// Song row plus 4 difficulty rows (plan § 3.2).
const DEFAULT_H: f32 = SONG_H + 4.0 * DIFF_H;
const MIN_H: f32 = SONG_H + DIFF_H;
const MAX_H: f32 = SONG_H + 12.0 * DIFF_H;
/// The largest share of the editor's height the panel may take.
const MAX_SHARE: f32 = 0.25;
/// Timeline geometry, private in `timeline.rs` (at its size cap): the overview strip at its
/// bottom, the volume lane and the mixer's tallest height.
const TL_OVERVIEW_H: f32 = 45.0;
const TL_VOLUME_H: f32 = 160.0;
const TL_MIXER_MAX_H: f32 = 300.0;
/// Repaint while the summary job runs (M4).
const JOB_REPAINT: Duration = Duration::from_millis(100);
/// Repaint after an edit, just past the application's 300 ms open-row debounce (M4).
const EDIT_REPAINT: Duration = Duration::from_millis(320);
/// Diamond half-heights by column distance from the centre (0, 1, 2): a 5-column diamond.
const DIAMOND: [usize; 3] = [9, 6, 3];

/// A difficulty texture's key (M2): path, row revision, duration bits, texture width.
type RowKey = (PathBuf, u64, u64, usize);

/// The Song row texture's key (M7): waveform (pointer, length, revision), duration bits, texture
/// width and the red lines and kiai it shows.
#[derive(Clone, Debug, PartialEq)]
struct SongKey {
    wave: (usize, usize, u64),
    duration: u64,
    width: usize,
    lane: SongLane,
}

/// The panel's textures: one per difficulty row plus the Song row.
#[derive(Default)]
pub(crate) struct Textures {
    folder: PathBuf,
    rows: HashMap<PathBuf, (RowKey, TextureHandle)>,
    song: Option<(SongKey, TextureHandle)>,
    /// How many textures were uploaded (`load_texture` or `set`), for the smoke tests.
    pub(crate) uploads: usize,
}

impl Textures {
    /// The row's texture, uploaded again only when its key changed.
    pub(crate) fn sync_row(&mut self, ctx: &egui::Context, row: &DiffSummary, duration_ms: f64) -> TextureId {
        let key: RowKey = (row.path.clone(), row.revision, duration_ms.to_bits(), TEX_W);
        let entry = self.rows.get_mut(&row.path);
        match entry {
            Some((old, handle)) if *old == key => handle.id(),
            Some((old, handle)) => {
                handle.set(rasterize_row(&row.hits, duration_ms), TextureOptions::LINEAR);
                *old = key;
                self.uploads += 1;
                handle.id()
            }
            None => {
                let handle = ctx.load_texture("mapset-overview-row", rasterize_row(&row.hits, duration_ms), TextureOptions::LINEAR);
                let id = handle.id();
                self.rows.insert(row.path.clone(), (key, handle));
                self.uploads += 1;
                id
            }
        }
    }

    fn sync_song(&mut self, ctx: &egui::Context, key: SongKey, image: impl FnOnce() -> ColorImage) -> TextureId {
        match &mut self.song {
            Some((old, handle)) if *old == key => handle.id(),
            Some((old, handle)) => {
                handle.set(image(), TextureOptions::LINEAR);
                *old = key;
                self.uploads += 1;
                handle.id()
            }
            None => {
                let handle = ctx.load_texture("mapset-overview-song", image(), TextureOptions::LINEAR);
                let id = handle.id();
                self.song = Some((key, handle));
                self.uploads += 1;
                id
            }
        }
    }

    /// Every texture id the panel draws with (Song row included).
    #[cfg(test)]
    pub(crate) fn ids(&self) -> Vec<TextureId> {
        self.song.iter().map(|(_, h)| h.id()).chain(self.rows.values().map(|(_, h)| h.id())).collect()
    }
}

/// The panel's state, kept in egui's memory. On/off and the height are preferences
/// (`show_mapset_overview`, `mapset_overview_height`).
#[derive(Default)]
pub(crate) struct State {
    pub(crate) textures: Textures,
    mipmap: Option<((usize, usize, u64), crate::wave::WaveMipmap)>,
    /// The overview revision and history version the row duration was taken at.
    seen: Option<(u64, Option<u64>)>,
    duration_ms: f64,
    /// The history version a repaint was last asked for.
    repaint_version: Option<u64>,
    /// Repaint until this instant (egui forgets a delayed repaint after any other frame).
    repaint_until: Option<std::time::Instant>,
}

impl State {
    /// The duration the rows are baked against. It moves with the overview revision, so an edit
    /// that also moves the song end re-bakes each row once, after the open row's debounce. Without
    /// a pending edit (the song finished decoding) it follows the app at once.
    pub(crate) fn duration(&mut self, app: &Application, revision: u64) -> f64 {
        let version = app.document().map(|d| d.composer.history.version());
        let now = app.duration_ms();
        match self.seen {
            Some((r, v)) if r == revision => {
                if v == version {
                    self.duration_ms = now;
                }
            }
            _ => {
                self.seen = Some((revision, version));
                self.duration_ms = now;
            }
        }
        self.duration_ms
    }

    /// Repaints while the summary job runs and once after an edit's debounce (M4), so nothing
    /// waits for the mouse to move.
    pub(crate) fn schedule_repaints(&mut self, ctx: &egui::Context, app: &Application) {
        if app.mapset_overview_in_flight() {
            ctx.request_repaint_after(JOB_REPAINT);
        }
        let version = app.document().map(|d| d.composer.history.version());
        if version != self.repaint_version {
            self.repaint_version = version;
            self.repaint_until = Some(std::time::Instant::now() + EDIT_REPAINT);
        }
        if let Some(until) = self.repaint_until {
            match until.checked_duration_since(std::time::Instant::now()) {
                Some(left) => ctx.request_repaint_after(left),
                None => {
                    self.repaint_until = None;
                    ctx.request_repaint();
                }
            }
        }
    }

    pub(crate) fn song_texture(&mut self, ctx: &egui::Context, app: &Application, lane: &SongLane, duration_ms: f64) -> TextureId {
        let bins = app.active_waveform();
        let wave = (bins.as_ptr() as usize, bins.len(), app.waveform_revision());
        if self.mipmap.as_ref().is_none_or(|(k, _)| *k != wave) {
            self.mipmap = Some((wave, crate::wave::WaveMipmap::build(bins)));
        }
        let key = SongKey { wave, duration: duration_ms.to_bits(), width: TEX_W, lane: lane.clone() };
        let mipmap = self.mipmap.as_ref().map(|(_, m)| m);
        self.textures.sync_song(ctx, key, || rasterize_song(bins, mipmap, lane, duration_ms))
    }
}

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<State>>);

/// The panel's state (one per egui context).
pub(crate) fn state(ctx: &egui::Context) -> Arc<Mutex<State>> {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Shared>(egui::Id::unique("mapset-overview-state")).0.clone())
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

/// Draws the panel at the top of `ui`. `allowed` is false in Keysounds mode; `view` is the
/// timeline's, whose room the panel keeps free. `songs` is the Start screen's Songs index cache
/// (star ratings come from it, off-thread); `None` leaves every row unrated. While the panel is
/// not drawn, no summary job and no star lookup runs (minor fix 6).
pub fn show(ui: &mut egui::Ui, app: &mut Application, allowed: bool, view: &crate::timeline::View, songs: Option<SongsIndexCache>) {
    let ctx = ui.ctx().clone();
    let shared = state(&ctx);
    let mut st = lock(&shared);
    if !allowed || !app.preferences().show_mapset_overview || app.document().is_none() {
        app.request_mapset_overview(false, None);
        return;
    }
    // The timeline keeps room for its lanes; the panel takes at most a quarter of what is left and
    // gives way entirely when not even the Song row fits (PL-FINDING-18).
    let floor = editor_floor(app.row_height(), view.song_height, app.preferences().show_controller, view.mixer);
    let Some(max_h) = panel_max(ui.available_height(), floor) else {
        app.request_mapset_overview(false, None);
        no_room_hint(ui);
        return;
    };
    app.request_mapset_overview(true, songs);
    st.schedule_repaints(&ctx, app);
    let p = crate::theme::palette();
    let wanted = app.preferences().mapset_overview_height.filter(|h| h.is_finite()).unwrap_or(DEFAULT_H);
    let resize_id = ui.scope_id().with(PANEL_ID).with("__resize");
    let shown = egui::Panel::top(PANEL_ID)
        .resizable(true)
        .default_size(wanted.clamp(MIN_H, MAX_H).min(max_h))
        .size_range(MIN_H.min(max_h)..=max_h)
        .frame(egui::Frame::NONE.fill(p.panel))
        .show(ui, |ui| draw(ui, app, &mut st));
    // The user's height is written when the edge is let go, never while a small window clamps it.
    if ctx.read_response(resize_id).is_some_and(|r| r.drag_stopped()) {
        let height = shown.response.rect.height();
        app.update_preferences(|p| p.mapset_overview_height = Some(height));
        app.save_preferences();
    }
}

/// The panel's egui id salt (egui names its resize edge `<parent scope>.with(PANEL_ID).with("__resize")`).
const PANEL_ID: &str = "mapset-overview";

/// The no-room note's text.
pub(crate) const NO_ROOM: &str = "Mapset overview needs more room: make the window taller or close the mixer";

/// Ticked but no room (a small window, the mixer open): a short note at the top-right of the
/// timeline area (below the Base strip, where the panel would be) instead of a silent gap. It
/// floats on a filled frame, so it takes none of the timeline's height.
fn no_room_hint(ui: &egui::Ui) {
    let p = crate::theme::palette();
    let area = ui.available_rect_before_wrap();
    let at = pos2(area.right() - 8.0, area.top() + 4.0);
    egui::Area::new(egui::Id::unique("mapset-overview-no-room"))
        .fixed_pos(at)
        .pivot(egui::Align2::RIGHT_TOP)
        .interactable(false)
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(p.panel)
                .stroke(egui::Stroke::new(1.0, p.border))
                .corner_radius(4)
                .inner_margin(egui::Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.label(egui::RichText::new(NO_ROOM).size(11.0).color(p.muted));
                });
        });
}

/// The least height the timeline below the panel needs to paint two whole lane rows (a folder
/// header and a lane): ruler, Song bar, the lower lane (volume or mixer, when shown), two rows and
/// the overview strip. Mirrors the layout in `timeline::show`.
pub(crate) fn editor_floor(row_h: f32, song_height: f32, controller: bool, mixer: bool) -> f32 {
    let lower = match (controller, mixer) {
        (false, _) => 0.0,
        (true, false) => TL_VOLUME_H,
        (true, true) => TL_MIXER_MAX_H,
    };
    crate::timeline::RULER_H + crate::timeline_ux::clamp_song_height(song_height) + lower + 2.0 * row_h.max(0.0) + TL_OVERVIEW_H
}

/// The panel's largest height in `available` px with `floor` px kept for the timeline: at most a
/// quarter of `available`, never into the floor. None when not even the Song row fits.
pub(crate) fn panel_max(available: f32, floor: f32) -> Option<f32> {
    let max_h = (available * MAX_SHARE).min(MAX_H).min(available - floor);
    (max_h >= SONG_H).then_some(max_h)
}

fn draw(ui: &mut egui::Ui, app: &Application, st: &mut State) {
    let ctx = ui.ctx().clone();
    let ov = app.mapset_overview();
    if st.textures.folder != ov.folder {
        let uploads = st.textures.uploads;
        st.textures = Textures { folder: ov.folder.clone(), uploads, ..Default::default() };
    }
    st.textures.rows.retain(|path, _| ov.rows.iter().any(|r| &r.path == path));
    let duration = st.duration(app, ov.revision);
    let header_w = crate::timeline::header_width(ctx.content_rect().width());
    let open = app.document().map(|d| d.path.clone());
    let p = crate::theme::palette();
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let song = st.song_texture(&ctx, app, &ov.song, duration);
        let (rect, painter) = row_rect(ui, SONG_H, "Mapset overview: Song");
        painter.text(pos2(rect.left() + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, "Song", egui::FontId::proportional(12.0), p.text);
        paint_texture(&painter, rect, header_w, song);
        for row in &ov.rows {
            let (rect, painter) = row_rect(ui, DIFF_H, &format!("Mapset overview: {}", row.version));
            let stars = rounded_stars(ov.stars.get(&row.path).copied().flatten());
            let badge = Rect::from_min_size(pos2(rect.left() + 4.0, rect.top() + 4.0), vec2(46.0, rect.height() - 8.0));
            let (fill, ink) = tier_colors(sr_tier(stars));
            painter.rect_filled(badge, 3.0, fill);
            let badge_text = stars.map_or_else(|| "–".to_string(), |s| format!("{s:.2}★"));
            painter.text(badge.center(), egui::Align2::CENTER_CENTER, badge_text, egui::FontId::proportional(11.0), ink);
            // Header text stays inside the header column, never under the diamonds.
            let header = painter.with_clip_rect(Rect::from_min_max(rect.min, pos2(rect.left() + header_w, rect.bottom())).intersect(painter.clip_rect()));
            let text_left = badge.right() + 6.0;
            let galley = header.layout_no_wrap(row.version.clone(), egui::FontId::proportional(12.0), p.text);
            let version_w = galley.size().x;
            header.galley(pos2(text_left, rect.center().y - galley.size().y / 2.0), galley, p.text);
            header.text(pos2(text_left + version_w + 6.0, rect.center().y), egui::Align2::LEFT_CENTER, &row.creator, egui::FontId::proportional(11.0), p.secondary);
            match &row.status {
                RowStatus::Ready => {
                    let id = st.textures.sync_row(&ctx, row, duration);
                    paint_texture(&painter, rect, header_w, id);
                }
                status => {
                    let note = status_note(status);
                    painter.text(pos2(rect.left() + header_w + 8.0, rect.center().y), egui::Align2::LEFT_CENTER, note, egui::FontId::proportional(11.0), p.muted);
                }
            }
            if open.as_ref() == Some(&row.path) {
                painter.rect_stroke(rect.shrink(0.5), 0.0, egui::Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
            }
        }
    });
}

/// Allocates one full-width row (hover only: the panel never edits) and names it for screen readers.
fn row_rect(ui: &mut egui::Ui, height: f32, label: &str) -> (Rect, egui::Painter) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label));
    (rect, ui.painter_at(rect))
}

/// One textured quad over the row's time area, which lines up with the timeline's.
pub(crate) fn paint_texture(painter: &egui::Painter, rect: Rect, header_w: f32, id: TextureId) {
    let area = Rect::from_min_max(pos2(rect.left() + header_w, rect.top()), rect.max);
    if area.width() > 0.0 {
        painter.image(id, area, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

pub(crate) fn status_note(status: &RowStatus) -> String {
    match status {
        RowStatus::Ready => String::new(),
        RowStatus::UnsupportedMode { mode } => {
            let name = match mode {
                1 => "osu!taiko",
                2 => "osu!catch",
                3 => "osu!mania",
                _ => "This",
            };
            format!("{name} difficulty: not shown")
        }
        RowStatus::Unreadable { .. } => "Could not read this difficulty".to_string(),
    }
}

/// Badge fill and text color per star-rating tier (osu! difficulty colors; dark ink up to Insane,
/// white on Expert, Expert+ and Unrated).
pub(crate) fn tier_colors(tier: Tier) -> (Color32, Color32) {
    let ink = Color32::from_rgb(0x09, 0x09, 0x0b);
    match tier {
        Tier::Easy => (Color32::from_rgb(0x4f, 0xc0, 0xff), ink),
        Tier::Normal => (Color32::from_rgb(0x4f, 0xfd, 0x70), ink),
        Tier::Hard => (Color32::from_rgb(0xf6, 0xc1, 0x5c), ink),
        Tier::Insane => (Color32::from_rgb(0xe8, 0x4d, 0x74), ink),
        // White ink: dark ink on this purple is about 3.7:1, under AA for 11 px text.
        Tier::Expert => (Color32::from_rgb(0x79, 0x43, 0xf2), Color32::WHITE),
        Tier::ExpertPlus => (Color32::from_rgb(0x1a, 0x1a, 0x1a), Color32::WHITE),
        Tier::Unrated => (Color32::from_rgb(0x52, 0x52, 0x5b), Color32::WHITE),
    }
}

/// The texture column of `ms` over `duration_ms`.
fn column_of(ms: f64, duration_ms: f64) -> usize {
    ((ms / duration_ms).clamp(0.0, 1.0) * TEX_W as f64).floor().min((TEX_W - 1) as f64) as usize
}

/// A difficulty row's texture: one 5-column diamond per hit in its volume color (OD3). Where hits
/// share columns the loudest wins.
pub(crate) fn rasterize_row(hits: &[(f64, u8)], duration_ms: f64) -> ColorImage {
    let mut image = ColorImage::filled([TEX_W, ROW_TEX_H], Color32::TRANSPARENT);
    if duration_ms <= 0.0 || !duration_ms.is_finite() {
        return image;
    }
    // Quiet hits first, so a louder hit paints over them.
    let mut order: Vec<&(f64, u8)> = hits.iter().filter(|h| h.0.is_finite()).collect();
    order.sort_by_key(|h| h.1);
    let mid = ROW_TEX_H as f32 / 2.0;
    for &&(ms, volume) in &order {
        let centre = column_of(ms, duration_ms) as isize;
        let color = crate::timeline::overview_colour(i32::from(volume));
        for dx in -2isize..=2 {
            let x = centre + dx;
            if !(0..TEX_W as isize).contains(&x) {
                continue;
            }
            let half = DIAMOND[dx.unsigned_abs()] as f32;
            for y in 0..ROW_TEX_H {
                if (y as f32 + 0.5 - mid).abs() <= half {
                    image[(x as usize, y)] = color;
                }
            }
        }
    }
    image
}

/// The Song row's texture: kiai bands, the waveform and red-line ticks (M7).
fn rasterize_song(bins: &[WaveBin], mipmap: Option<&crate::wave::WaveMipmap>, lane: &SongLane, duration_ms: f64) -> ColorImage {
    let mut image = ColorImage::filled([TEX_W, SONG_TEX_H], Color32::TRANSPARENT);
    if duration_ms <= 0.0 || !duration_ms.is_finite() {
        return image;
    }
    let kiai = Color32::from_rgba_unmultiplied(0xff, 0xaa, 0x28, 48);
    for &(start, end) in &lane.kiai {
        for x in column_of(start, duration_ms)..=column_of(end, duration_ms) {
            for y in 0..SONG_TEX_H {
                image[(x, y)] = kiai;
            }
        }
    }
    if let Some(mipmap) = mipmap.filter(|_| !bins.is_empty()) {
        let mid = SONG_TEX_H as f32 / 2.0;
        let per_col = bins.len() as f64 / TEX_W as f64;
        for x in 0..TEX_W {
            let a = (x as f64 * per_col).floor() as usize;
            if a >= bins.len() {
                break;
            }
            let b = (((x + 1) as f64 * per_col).ceil() as usize).max(a + 1).min(bins.len());
            let Some(c) = mipmap.column_range(bins, a, b, mid) else { continue };
            for y in 0..SONG_TEX_H {
                let dy = y as f32 + 0.5 - mid;
                if (dy < 0.0 && -dy <= c.peak_l) || (dy >= 0.0 && dy <= c.peak_r) {
                    image[(x, y)] = c.colour;
                }
            }
        }
    }
    let red = Color32::from_rgba_unmultiplied(0xff, 0x4d, 0x4d, 220);
    for &ms in &lane.red_lines {
        if ms >= 0.0 && ms <= duration_ms {
            let x = column_of(ms, duration_ms);
            for y in 0..SONG_TEX_H {
                image[(x, y)] = red;
            }
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::mapset_overview::RowSource;

    fn color_at(image: &ColorImage, x: usize) -> Color32 {
        image[(x, ROW_TEX_H / 2)]
    }

    #[test]
    fn rasterize_puts_one_diamond_per_hit_in_its_volume_color() {
        let duration = 10_000.0;
        let image = rasterize_row(&[(0.0, 30), (duration / 2.0, 60), (duration, 90)], duration);
        assert_eq!(image.size, [TEX_W, ROW_TEX_H]);
        let (blue, purple, pink) = (crate::timeline::overview_colour(30), crate::timeline::overview_colour(60), crate::timeline::overview_colour(90));
        // Start: centre column 0, two columns to the right.
        for x in 0..=2 {
            assert_eq!(color_at(&image, x), blue, "column {x}");
        }
        assert_eq!(color_at(&image, 3), Color32::TRANSPARENT);
        // Middle: centre column 1024 (1023-1024), ±2 columns.
        for x in 1022..=1026 {
            assert_eq!(color_at(&image, x), purple, "column {x}");
        }
        assert_eq!(color_at(&image, 1021), Color32::TRANSPARENT);
        assert_eq!(color_at(&image, 1027), Color32::TRANSPARENT);
        // End: centre column 2047, two columns to the left.
        for x in 2045..=2047 {
            assert_eq!(color_at(&image, x), pink, "column {x}");
        }
        assert_eq!(color_at(&image, 2044), Color32::TRANSPARENT);
        // A diamond: tallest in the centre column, shorter at the edges.
        let height = |x: usize| (0..ROW_TEX_H).filter(|&y| image[(x, y)] != Color32::TRANSPARENT).count();
        assert!(height(1024) > height(1025) && height(1025) > height(1026) && height(1026) > 0);
        // Nothing else is painted.
        let painted = image.pixels.iter().filter(|c| **c != Color32::TRANSPARENT).count();
        let per_diamond: usize = (1022..=1026).map(height).sum();
        assert_eq!(painted, (0..=2).map(height).sum::<usize>() + per_diamond + (2045..=2047).map(height).sum::<usize>());
    }

    #[test]
    fn rasterize_keeps_the_loudest_when_hits_share_a_column() {
        let loud = crate::timeline::overview_colour(90);
        for hits in [[(5000.0, 90), (5000.0, 20)], [(5000.0, 20), (5000.0, 90)]] {
            let image = rasterize_row(&hits, 10_000.0);
            assert_eq!(color_at(&image, 1024), loud);
        }
        // Overlapping diamonds one column apart: the loud one covers the shared columns.
        let image = rasterize_row(&[(5000.0, 90), (5005.0, 20)], 10_000.0);
        assert_eq!(color_at(&image, 1024), loud);
        assert_eq!(color_at(&image, 1025), loud);
    }

    fn summary(revision: u64) -> DiffSummary {
        DiffSummary {
            path: PathBuf::from("Hard.osu"),
            version: "Hard".into(),
            creator: "m".into(),
            mode: 0,
            status: RowStatus::Ready,
            is_hs: false,
            hits: vec![(1000.0, 70)],
            stamp: None,
            revision,
            source: RowSource::Disk,
            stale: false,
        }
    }

    #[test]
    fn duration_change_rerasterizes() {
        let ctx = egui::Context::default();
        let mut textures = Textures::default();
        let id = textures.sync_row(&ctx, &summary(1), 4000.0);
        assert_eq!(textures.uploads, 1);
        assert_eq!(textures.sync_row(&ctx, &summary(1), 4000.0), id);
        assert_eq!(textures.uploads, 1, "same key: no upload");
        assert_eq!(textures.sync_row(&ctx, &summary(1), 8000.0), id, "the handle is reused with set()");
        assert_eq!(textures.uploads, 2, "a new duration re-bakes the row");
        textures.sync_row(&ctx, &summary(2), 8000.0);
        assert_eq!(textures.uploads, 3, "a new revision re-bakes the row");
        assert_eq!(textures.ids(), vec![id]);
    }

    #[test]
    fn rasterize_song_draws_kiai_bands_and_red_lines() {
        let lane = SongLane { red_lines: vec![3000.0, 5000.0, -10.0, 12_000.0], kiai: vec![(2000.0, 4000.0)] };
        let image = rasterize_song(&[], None, &lane, 10_000.0);
        assert_eq!(image.size, [TEX_W, SONG_TEX_H]);
        let column = |x: usize| (0..SONG_TEX_H).map(|y| image[(x, y)]).collect::<Vec<_>>();
        let red = Color32::from_rgba_unmultiplied(0xff, 0x4d, 0x4d, 220);
        let kiai = Color32::from_rgba_unmultiplied(0xff, 0xaa, 0x28, 48);
        // The kiai band covers columns 409..=819 (2000 and 4000 ms of 10 s), full height.
        for x in [409, 500, 819] {
            assert!(column(x).iter().all(|&c| c == kiai), "kiai column {x}");
        }
        assert!(column(408).iter().all(|&c| c == Color32::TRANSPARENT));
        assert!(column(820).iter().all(|&c| c == Color32::TRANSPARENT));
        // Red lines draw over the kiai band and outside it, full height.
        assert!(column(614).iter().all(|&c| c == red), "red line at 3000 ms inside kiai");
        assert!(column(1024).iter().all(|&c| c == red), "red line at 5000 ms");
        // Nothing else: red lines before 0 or past the end are not drawn (no clamped edge column).
        assert!(column(0).iter().all(|&c| c == Color32::TRANSPARENT));
        assert!(column(TEX_W - 1).iter().all(|&c| c == Color32::TRANSPARENT));
        let painted = (0..TEX_W).filter(|&x| column(x).iter().any(|&c| c != Color32::TRANSPARENT)).count();
        assert_eq!(painted, (409..=819).count() + 1);
        // No duration: an empty picture.
        let empty = rasterize_song(&[], None, &lane, 0.0);
        assert!(empty.pixels.iter().all(|&c| c == Color32::TRANSPARENT));
    }

    #[test]
    fn panel_keeps_the_timeline_floor() {
        // 1024x640 with default preferences: 464 px under the strip, the timeline needs 389.
        let floor = editor_floor(30.0, crate::timeline_ux::SONG_H_DEFAULT, true, false);
        assert_eq!(floor, 40.0 + 84.0 + 160.0 + 60.0 + 45.0);
        assert_eq!(panel_max(464.0, floor), Some(75.0), "shrinks below the quarter share");
        assert_eq!(panel_max(900.0, floor), Some(225.0), "a quarter in a roomy window");
        assert_eq!(panel_max(4000.0, floor), Some(MAX_H));
        assert_eq!(panel_max(floor + SONG_H - 1.0, floor), None, "gives way when not even the Song row fits");
        assert_eq!(panel_max(floor + SONG_H, floor), Some(SONG_H));
        // The mixer and a taller Song bar need more; no controller needs less.
        assert!(editor_floor(30.0, 200.0, true, true) > floor);
        assert!(editor_floor(30.0, crate::timeline_ux::SONG_H_DEFAULT, false, false) < floor);
    }
}
