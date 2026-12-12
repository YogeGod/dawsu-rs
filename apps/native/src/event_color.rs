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

/// Resolves direct fill color for a Hitsounds/Drums hit diamond (`W3-Q2` Option A):
/// - Muted hit or muted row -> `MUTED_HIT` (`custom = false`)
/// - Explicit event override -> direct RGB fill (`custom = true`)
/// - Track/lane custom color -> direct RGB fill (`custom = true`)
/// - Default -> classic `theme::volume_colour(volume)` (`custom = false`)
pub fn resolve_hitsound_fill(muted: bool, volume: Option<i32>, track_hex: Option<&str>, event_rgb: Option<[u8; 3]>) -> (Color32, bool) {
    let Some(vol) = volume.filter(|_| !muted) else {
        return (crate::theme::MUTED_HIT, false);
    };
    if let Some([r, g, b]) = event_rgb {
        return (Color32::from_rgb(r, g, b), true);
    }
    if let Some(c) = track_hex.and_then(parse_hex_color32) {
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

/// Computes the clamped bottom volume-bar rects `(track_rect, fill_rect)` for a Hitsounds diamond,
/// guaranteed to stay inside `[row_top, row_top + row_h]`.
pub fn hit_volume_bar_rects(x: f32, mid: f32, row_top: f32, row_h: f32, volume: i32) -> (Rect, Rect) {
    let w = 14.0;
    let h = 2.5;
    let bar_bottom = (row_top + row_h - 1.5).min(mid + 10.5);
    let bar_top = (bar_bottom - h).max(row_top + 1.0);
    let left = x - w * 0.5;
    let frac = (volume.clamp(0, 100) as f32) / 100.0;
    let fill_w = (w * frac).max(if volume > 0 { 2.0 } else { 0.0 }).min(w);
    let track = Rect::from_min_max(Pos2::new(left, bar_top), Pos2::new(left + w, bar_bottom));
    let fill = Rect::from_min_max(Pos2::new(left, bar_top), Pos2::new(left + fill_w, bar_bottom));
    (track, fill)
}

/// Paints a subtle volume-legibility bottom bar under a custom-colored Hitsounds hit diamond,
/// clipped strictly inside the lane row bounds.
pub fn paint_hit_volume_bar(painter: &egui::Painter, x: f32, mid: f32, row_top: f32, row_h: f32, volume: i32) {
    let (track, fill) = hit_volume_bar_rects(x, mid, row_top, row_h, volume);
    painter.rect_filled(track, crate::theme::RADIUS_MARK, Color32::from_black_alpha(150));
    if fill.width() > 0.0 {
        painter.rect_filled(fill, crate::theme::RADIUS_MARK, Color32::from_white_alpha(230));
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
        let (c, custom) = resolve_hitsound_fill(true, Some(90), Some("#10b981"), Some([0xf5, 0x9e, 0x0b]));
        assert_eq!(c, crate::theme::MUTED_HIT);
        assert!(!custom);

        let (c, custom) = resolve_hitsound_fill(false, Some(90), Some("#10b981"), Some([0xf5, 0x9e, 0x0b]));
        assert_eq!(c, Color32::from_rgb(0xf5, 0x9e, 0x0b));
        assert!(custom, "explicit event override must beat track color");

        let (c, custom) = resolve_hitsound_fill(false, Some(90), Some("#10b981"), None);
        assert_eq!(c, Color32::from_rgb(0x10, 0xb9, 0x81));
        assert!(custom, "track color must beat default volume ramp");

        let (c, custom) = resolve_hitsound_fill(false, Some(90), None, None);
        assert_eq!(c, crate::theme::volume_colour(90));
        assert!(!custom, "default falls back to classic volume ramp");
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
            let (track, fill) = hit_volume_bar_rects(200.0, mid, row_top, row_h, 50);
            assert!(track.top() >= row_top);
            assert!(track.bottom() <= row_top + row_h);
            assert!(fill.width() > 0.0 && fill.width() < track.width());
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
