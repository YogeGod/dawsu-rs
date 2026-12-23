//! Direct track/event fill resolution, clamped bottom volume bar legibility, and
//! Volume/Velocity lane stem coloring (`W3-Q2` Option A).

use eframe::egui::{self, Color32, Pos2, Rect};

/// Parses a `#rrggbb` hex string into an opaque [`Color32`].
pub fn parse_hex_color32(hex: &str) -> Option<Color32> {
    let s = hex.trim();
    if s.len() != 7 || !s.is_ascii() || !s.starts_with('#') {
        return None;
    }
    let r = u8::from_str_radix(&s[1..3], 16).ok()?;
    let g = u8::from_str_radix(&s[3..5], 16).ok()?;
    let b = u8::from_str_radix(&s[5..7], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

/// Parses a `#rrggbb` hex string into `[r, g, b]`.
pub fn parse_hex_rgb(hex: &str) -> Option<[u8; 3]> {
    let c = parse_hex_color32(hex)?;
    Some([c.r(), c.g(), c.b()])
}

/// Formats `[r, g, b]` as lowercase `#rrggbb`.
pub fn rgb_to_hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// How Hitsounds and Drums notes are filled (View › Note colors, Preferences › Editor view).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoteColors {
    /// The volume ramp (blue, purple, red); a lane color does not fill the note.
    #[default]
    Volume,
    /// The lane's own color (on a Drums view lane: the drum row's color).
    Lane,
}

impl NoteColors {
    fn id(self) -> &'static str {
        match self {
            NoteColors::Volume => "volume",
            NoteColors::Lane => "lane",
        }
    }

    /// Reads a saved choice; anything unknown is the default (Volume).
    pub fn parse(text: &str) -> NoteColors {
        if text.trim() == "lane" { NoteColors::Lane } else { NoteColors::Volume }
    }
}

/// The file in the data folder that keeps the Note colors choice.
const NOTE_COLORS_FILE: &str = "note-colors.txt";

thread_local! {
    /// The choice the UI thread paints with, and the data folder it was read from.
    static NOTE_COLORS: std::cell::Cell<NoteColors> = const { std::cell::Cell::new(NoteColors::Volume) };
    static NOTE_COLORS_ROOT: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// The Note colors choice the timeline paints with now.
pub fn note_colors() -> NoteColors {
    NOTE_COLORS.with(std::cell::Cell::get)
}

/// The saved Note colors choice in `data_root` (Volume when none is saved).
pub fn read_note_colors(data_root: &std::path::Path) -> NoteColors {
    std::fs::read_to_string(data_root.join(NOTE_COLORS_FILE)).map(|text| NoteColors::parse(&text)).unwrap_or_default()
}

/// Reads the saved choice once per data folder (cheap to call every frame).
pub fn load_note_colors(data_root: &std::path::Path) {
    let fresh = NOTE_COLORS_ROOT.with(|root| {
        let mut root = root.borrow_mut();
        if root.as_deref() == Some(data_root) {
            return false;
        }
        *root = Some(data_root.to_path_buf());
        true
    });
    if fresh {
        NOTE_COLORS.with(|c| c.set(read_note_colors(data_root)));
    }
}

/// Uses `mode` at once and saves it in `data_root`.
pub fn set_note_colors(data_root: &std::path::Path, mode: NoteColors) -> Result<(), String> {
    NOTE_COLORS.with(|c| c.set(mode));
    NOTE_COLORS_ROOT.with(|root| *root.borrow_mut() = Some(data_root.to_path_buf()));
    dawsu_foundation::safe_write::write_new(&data_root.join(NOTE_COLORS_FILE), mode.id().as_bytes()).map_err(|e| e.to_string())
}

/// The two Note colors choices as radio buttons (the View menu and Preferences use the same ones).
/// Returns true when the user picked one.
pub fn note_colors_radios(ui: &mut egui::Ui, data_root: &std::path::Path) -> bool {
    let now = note_colors();
    let mut picked = None;
    for (mode, label, tip) in [
        (NoteColors::Volume, "Volume", "Notes show their volume: blue is quiet, red is loud."),
        (NoteColors::Lane, "Lane color", "Notes show their lane's color. The bar under each note shows its volume."),
    ] {
        if crate::chrome::radio(ui, now == mode, label).on_hover_text(tip).clicked() {
            picked = Some(mode);
        }
    }
    let Some(mode) = picked else { return false };
    if let Err(error) = set_note_colors(data_root, mode) {
        crate::toasts::show(crate::toasts::Input {
            tone: "error",
            title: "Note colors not saved".into(),
            body: format!("{error}\nThe change applies now but is lost when dawsu! restarts."),
            ..Default::default()
        });
    }
    true
}

/// Resolves direct fill color for a Hitsounds/Drums hit diamond (`W3-Q2` Option A):
/// - Muted hit or muted row -> `MUTED_HIT` (`custom = false`)
/// - Explicit event override -> direct RGB fill (`custom = true`)
/// - Track/lane custom color, only in [`NoteColors::Lane`] -> direct RGB fill (`custom = true`)
/// - Default -> classic `theme::volume_colour(volume)` (`custom = false`)
pub fn resolve_hitsound_fill(mode: NoteColors, muted: bool, volume: Option<i32>, track_hex: Option<&str>, event_rgb: Option<[u8; 3]>) -> (Color32, bool) {
    let Some(vol) = volume.filter(|_| !muted) else {
        return (crate::theme::MUTED_HIT, false);
    };
    if let Some([r, g, b]) = event_rgb {
        return (Color32::from_rgb(r, g, b), true);
    }
    if mode == NoteColors::Lane
        && let Some(c) = track_hex.and_then(parse_hex_color32)
    {
        return (c, true);
    }
    (crate::theme::volume_colour(vol), false)
}

/// Resolves direct fill color for a Keysounds piano-roll note or velocity stem:
/// - `state == 0` (muted / unsynced-ignored / inaudible track) -> `palette.disabled` (`custom = false`)
/// - Explicit note color override -> direct color (`custom = true`)
/// - Track custom color -> direct color (`custom = true`)
/// - Default -> classic `keysounds::velocity_colour(velocity)` (`custom = false`)
pub fn resolve_keysound_fill(state: u8, velocity: u8, track_hex: Option<&str>, note_hex: Option<&str>) -> (Color32, bool) {
    if state == 0 {
        return (crate::theme::palette().disabled, false);
    }
    if let Some(c) = note_hex.and_then(parse_hex_color32) {
        return (c, true);
    }
    if let Some(c) = track_hex.and_then(parse_hex_color32) {
        return (c, true);
    }
    (crate::keysounds::velocity_colour(f64::from(velocity)), false)
}

/// Resolves the Volume lane stem color for a bar: uses custom event/track RGB when present,
/// falling back to `theme::volume_colour(volume)`. Pure white top cap stays reserved for `selected`.
pub fn resolve_volume_stem_color(volume: i32, custom_rgb: Option<[u8; 3]>) -> Color32 {
    match custom_rgb {
        Some([r, g, b]) => Color32::from_rgb(r, g, b),
        None => crate::theme::volume_colour(volume),
    }
}

/// Width of the volume meter under a hit diamond, in px.
pub const VOLUME_METER_W: f32 = 12.0;
/// Height of the volume meter, in px (a fully rounded pill).
pub const VOLUME_METER_H: f32 = 3.0;
/// Smallest diamond half-size (px) that still shows a meter: smaller notes are too small to read.
pub const VOLUME_METER_MIN_RADIUS: f32 = 7.0;
/// Space kept between a meter and the next note's meter, in px.
pub const VOLUME_METER_GAP: f32 = 4.0;

/// Whether a hit diamond of half-size `radius` shows its volume meter, with the nearest other note
/// `neighbour_px` away (`f32::INFINITY` when alone): hidden on notes too small to read and where the
/// meter would touch the next note's meter.
pub fn volume_meter_visible(radius: f32, neighbour_px: f32) -> bool {
    radius >= VOLUME_METER_MIN_RADIUS && neighbour_px >= VOLUME_METER_W + VOLUME_METER_GAP
}

/// The meter's bottom edge for a diamond at `mid` with half-size `radius`: just past the lower tip,
/// above the 2 px merge underline when the hit has one, and inside the lane.
pub fn volume_meter_bottom(mid: f32, radius: f32, row_top: f32, row_h: f32, merged: bool) -> f32 {
    // 1 px clear of the lower tip when the lane has room; the merge underline owns that spot.
    let bottom = if merged { mid + radius - 2.5 } else { mid + radius + 1.0 + VOLUME_METER_H };
    bottom.min(row_top + row_h - 1.0)
}

/// The volume meter rects `(track, fill)` with its bottom edge at `bottom`, always inside
/// `[row_top, row_top + row_h]`.
pub fn hit_volume_bar_rects(x: f32, bottom: f32, row_top: f32, row_h: f32, volume: i32) -> (Rect, Rect) {
    let w = VOLUME_METER_W;
    let bar_bottom = bottom.min(row_top + row_h - 1.0);
    let bar_top = (bar_bottom - VOLUME_METER_H).max(row_top + 1.0);
    let left = x - w * 0.5;
    let frac = (volume.clamp(0, 100) as f32) / 100.0;
    let fill_w = (w * frac).max(if volume > 0 { VOLUME_METER_H } else { 0.0 }).min(w);
    let track = Rect::from_min_max(Pos2::new(left, bar_top), Pos2::new(left + w, bar_bottom));
    let fill = Rect::from_min_max(Pos2::new(left, bar_top), Pos2::new(left + fill_w, bar_bottom));
    (track, fill)
}

/// The meter's `(track, fill)` colors: in Lane color mode a neutral track with a bright fill, in
/// Volume mode a faint one, so it does not repeat what the note's own fill already says.
pub fn volume_meter_colors(mode: NoteColors) -> (Color32, Color32) {
    match mode {
        NoteColors::Lane => (Color32::from_white_alpha(48), Color32::from_white_alpha(235)),
        NoteColors::Volume => (Color32::from_white_alpha(26), Color32::from_white_alpha(140)),
    }
}

/// Paints the volume meter under a hit diamond (`hit_paint::paint_row_hits` queues it with the
/// meter's bottom edge in `bottom`), snapped to whole pixels so it stays crisp at every zoom.
pub fn paint_hit_volume_bar(painter: &egui::Painter, x: f32, bottom: f32, row_top: f32, row_h: f32, volume: i32) {
    use egui::emath::GuiRounding as _;
    let ppp = painter.pixels_per_point();
    let (track, fill) = hit_volume_bar_rects(x, bottom, row_top, row_h, volume);
    let (track_colour, fill_colour) = volume_meter_colors(note_colors());
    let round = VOLUME_METER_H * 0.5;
    painter.rect_filled(track.round_to_pixels(ppp), round, track_colour);
    if fill.width() > 0.0 {
        painter.rect_filled(fill.round_to_pixels(ppp), round, fill_colour);
    }
}

/// Paints a subtle bottom velocity-legibility bar inside a custom-colored Keysounds note rect.
pub fn paint_note_volume_bar(painter: &egui::Painter, note_rect: Rect, velocity: u8) {
    if note_rect.height() < 8.0 || note_rect.width() < 6.0 {
        return;
    }
    let pad = 1.5;
    let inner_w = (note_rect.width() - pad * 2.0).max(2.0);
    let bar_h = 2.5f32.min((note_rect.height() * 0.25).max(1.5));
    let bar_bottom = note_rect.bottom() - 1.5;
    let bar_top = (bar_bottom - bar_h).max(note_rect.top() + 1.0);
    let left = note_rect.left() + pad;
    let track = Rect::from_min_max(Pos2::new(left, bar_top), Pos2::new(left + inner_w, bar_bottom));
    let frac = (f32::from(velocity.min(127)) / 127.0).clamp(0.0, 1.0);
    let fill_w = (inner_w * frac).max(2.0).min(inner_w);
    let fill = Rect::from_min_max(Pos2::new(left, bar_top), Pos2::new(left + fill_w, bar_bottom));
    painter.rect_filled(track, crate::theme::RADIUS_MARK, Color32::from_black_alpha(120));
    painter.rect_filled(fill, crate::theme::RADIUS_MARK, Color32::from_white_alpha(225));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hitsound_fill_precedence_respects_muted_event_track_default() {
        let lane = NoteColors::Lane;
        let (c, custom) = resolve_hitsound_fill(lane, true, Some(90), Some("#10b981"), Some([0xf5, 0x9e, 0x0b]));
        assert_eq!(c, crate::theme::MUTED_HIT);
        assert!(!custom);

        let (c, custom) = resolve_hitsound_fill(lane, false, Some(90), Some("#10b981"), Some([0xf5, 0x9e, 0x0b]));
        assert_eq!(c, Color32::from_rgb(0xf5, 0x9e, 0x0b));
        assert!(custom, "explicit event override must beat track color");

        let (c, custom) = resolve_hitsound_fill(lane, false, Some(90), Some("#10b981"), None);
        assert_eq!(c, Color32::from_rgb(0x10, 0xb9, 0x81));
        assert!(custom, "track color must beat default volume ramp");

        let (c, custom) = resolve_hitsound_fill(lane, false, Some(90), None, None);
        assert_eq!(c, crate::theme::volume_colour(90));
        assert!(!custom, "default falls back to classic volume ramp");
    }

    #[test]
    fn volume_mode_fills_with_volume_and_keeps_muted_and_per_hit_colors() {
        let volume = NoteColors::Volume;
        let (c, custom) = resolve_hitsound_fill(volume, false, Some(90), Some("#10b981"), None);
        assert_eq!(c, crate::theme::volume_colour(90), "a lane color does not hide the volume");
        assert!(!custom);
        let (c, _) = resolve_hitsound_fill(volume, false, Some(20), Some("#10b981"), None);
        assert_eq!(c, crate::theme::volume_colour(20));
        let (c, custom) = resolve_hitsound_fill(volume, false, Some(90), Some("#10b981"), Some([0xf5, 0x9e, 0x0b]));
        assert_eq!(c, Color32::from_rgb(0xf5, 0x9e, 0x0b), "a per-hit color still wins");
        assert!(custom);
        let (c, _) = resolve_hitsound_fill(volume, true, Some(90), Some("#10b981"), Some([0xf5, 0x9e, 0x0b]));
        assert_eq!(c, crate::theme::MUTED_HIT, "muted still wins");
        assert_eq!(NoteColors::default(), NoteColors::Volume, "Volume is the default");
    }

    #[test]
    fn note_colors_choice_round_trips_through_the_data_folder() {
        let scratch = dawsu_test_support::Scratch::new("note-colors-file");
        let root = scratch.path("data");
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(read_note_colors(&root), NoteColors::Volume, "nothing saved yet");
        set_note_colors(&root, NoteColors::Lane).unwrap();
        assert_eq!(read_note_colors(&root), NoteColors::Lane);
        assert_eq!(note_colors(), NoteColors::Lane);
        set_note_colors(&root, NoteColors::Volume).unwrap();
        assert_eq!(read_note_colors(&root), NoteColors::Volume);
        assert_eq!(NoteColors::parse("garbage"), NoteColors::Volume);
    }

    #[test]
    fn volume_meter_hides_on_small_or_crowded_notes() {
        assert!(volume_meter_visible(8.0, f32::INFINITY), "a lone default-size note shows it");
        assert!(volume_meter_visible(14.0, 16.0));
        assert!(!volume_meter_visible(6.5, f32::INFINITY), "too small to read");
        assert!(!volume_meter_visible(10.0, 15.0), "would touch the next note's meter");
    }

    #[test]
    fn volume_meter_styles_differ_by_mode() {
        let (lane_track, lane_fill) = volume_meter_colors(NoteColors::Lane);
        let (vol_track, vol_fill) = volume_meter_colors(NoteColors::Volume);
        assert!(lane_fill.a() > vol_fill.a(), "bright fill on lane colors, faint on volume colors");
        assert!(lane_track.a() > vol_track.a());
    }

    #[test]
    fn keysound_fill_precedence_respects_state_note_track_default() {
        let _palette = crate::smoke_tests::palette_lock();
        let (c, custom) = resolve_keysound_fill(0, 100, Some("#10b981"), Some("#f59e0b"));
        assert_eq!(c, crate::theme::palette().disabled);
        assert!(!custom);

        let (c, custom) = resolve_keysound_fill(2, 100, Some("#10b981"), Some("#f59e0b"));
        assert_eq!(c, Color32::from_rgb(0xf5, 0x9e, 0x0b));
        assert!(custom);

        let (c, custom) = resolve_keysound_fill(1, 100, Some("#10b981"), None);
        assert_eq!(c, Color32::from_rgb(0x10, 0xb9, 0x81));
        assert!(custom);
    }

    #[test]
    fn hit_volume_bar_stays_clamped_inside_short_and_tall_rows() {
        for row_h in [20.0f32, 28.0, 44.0] {
            let row_top = 100.0;
            let mid = row_top + row_h * 0.5;
            for (radius, merged) in [(8.0, false), (14.0, false), (14.0, true)] {
                let radius = f32::min(radius, row_h / 2.0 - 1.0);
                let bottom = volume_meter_bottom(mid, radius, row_top, row_h, merged);
                let (track, fill) = hit_volume_bar_rects(200.0, bottom, row_top, row_h, 50);
                assert!(track.top() >= row_top);
                assert!(track.bottom() <= row_top + row_h);
                assert!(fill.width() > 0.0 && fill.width() < track.width());
                if merged {
                    let (underline_top, _) = crate::hit_paint::merge_underline_y_range(row_top, row_h, mid, radius);
                    assert!(track.bottom() <= underline_top, "the meter stays above the merge underline (row {row_h})");
                }
            }
        }
    }

    #[test]
    fn parse_hex_color32_rejects_7_byte_non_ascii_without_panicking() {
        // "#" (1 byte) + "名前" (6 bytes) = 7 UTF-8 bytes; raw &s[1..3] panics if not ASCII-guarded.
        assert_eq!(parse_hex_color32("#名前"), None);
        assert_eq!(parse_hex_color32("#aあbc"), None);
        assert_eq!(parse_hex_color32("#10b981"), Some(Color32::from_rgb(0x10, 0xb9, 0x81)));
    }
}
