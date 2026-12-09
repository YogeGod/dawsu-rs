//! Signed-distance-field (SDF) capsule slider renderer with bounded LRU GPU texture cache
//! for Map Preview (`apps/native/src/preview.rs`).
//!
//! Replaces `egui::Shape::line` thick-stroke tessellation, which clipped/beveled sharp red-anchor
//! corners and double-blended semi-transparent joints and self-intersections.

use eframe::egui::{self, Color32, ColorImage, Mesh, Pos2, Rect, TextureHandle, TextureId, TextureOptions, Vec2, epaint::Vertex};
use std::path::PathBuf;

const MAX_STATIC_ENTRIES: usize = 24;
const MAX_SNAKING_SLOTS: usize = 8;
const STATIC_MAX_TEX_SIDE: f32 = 512.0;
const SNAKING_MAX_TEX_SIDE: f32 = 256.0;
const SNAKE_COMPLETE: u16 = u16::MAX;

/// Opaque RGB border and track base colours for one slider body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SliderStyle {
    pub border: Color32,
    pub track: Color32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct CacheKey {
    object_index: usize,
    border: Color32,
    track: Color32,
    snake_step: u16,
}

struct CacheEntry {
    key: CacheKey,
    texture: TextureHandle,
    bbox_rel: Rect,
    last_used: u64,
}

/// Bounded LRU slider texture cache (<= 32 GPU textures total) with reusable SDF scratch buffer.
#[derive(Default)]
pub struct SliderRenderCache {
    model_key: Option<(PathBuf, u64)>,
    view_key: Option<(u32, u32, u32, u32)>,
    entries: Vec<CacheEntry>,
    snaking_slots: Vec<CacheEntry>,
    dist_sq_buf: Vec<f32>,
    tick: u64,
}

impl SliderRenderCache {
    /// Clears cached slider textures when the open map, its generation, scale, DPI, or preview size changes.
    pub fn sync_context(&mut self, model_key: &(PathBuf, u64), scale: f64, ppp: f32, preview_size: Vec2) {
        let view = (
            (scale * 1000.0).round().max(0.0) as u32,
            (ppp * 100.0).round().max(1.0) as u32,
            preview_size.x.round().max(0.0) as u32,
            preview_size.y.round().max(0.0) as u32,
        );
        if self.model_key.as_ref() != Some(model_key) || self.view_key != Some(view) {
            self.model_key = Some(model_key.clone());
            self.view_key = Some(view);
            self.entries.clear();
            self.snaking_slots.clear();
        }
    }

    /// Total GPU textures currently held (static + snaking). Always `<= 32`.
    #[cfg(test)]
    pub fn texture_count(&self) -> usize {
        self.entries.len() + self.snaking_slots.len()
    }

    /// Paints a slider body at `alpha` using the cached SDF capsule texture.
    #[expect(clippy::too_many_arguments, reason = "slider geometry, view bounds, style and cache key")]
    pub fn paint(
        &mut self,
        painter: &egui::Painter,
        model_key: &(PathBuf, u64),
        object_index: usize,
        preview_rect: Rect,
        scale: f64,
        drawn_local: &[Pos2],
        r: f32,
        snake: f64,
        full_length_px: f32,
        style: SliderStyle,
        alpha: f64,
    ) {
        if drawn_local.is_empty() || !r.is_finite() || r <= 0.0 || !alpha.is_finite() || alpha <= 0.0 {
            return;
        }
        let ppp = painter.ctx().pixels_per_point().max(0.5);
        let preview_size = preview_rect.size();
        self.sync_context(model_key, scale, ppp, preview_size);

        let is_snaking = snake < 0.999;
        let snake_step = quantize_snake(snake, full_length_px);
        let key = CacheKey { object_index, border: style.border, track: style.track, snake_step };
        self.tick = self.tick.wrapping_add(1);
        let tick = self.tick;

        if !is_snaking {
            if let Some(entry) = self.entries.iter_mut().find(|e| e.key == key) {
                entry.last_used = tick;
                paint_cached(painter, &entry.texture, preview_rect.min, entry.bbox_rel, alpha);
                return;
            }
            let Some((image, bbox_rel)) = rasterize_slider_image(drawn_local, r, preview_size, ppp, STATIC_MAX_TEX_SIDE, style, &mut self.dist_sq_buf) else {
                return;
            };
            // Reuse an existing snaking handle for this object if present (avoiding fresh GPU IDs),
            // while still enforcing the static cache cap and deduplicating stale skin-style entries.
            let texture = if let Some(pos) = self.snaking_slots.iter().position(|e| e.key.object_index == object_index) {
                if let Some(stale) = self.entries.iter().position(|e| e.key.object_index == object_index) {
                    self.entries.swap_remove(stale);
                } else if self.entries.len() >= MAX_STATIC_ENTRIES {
                    let oldest = oldest_index(&self.entries);
                    self.entries.swap_remove(oldest);
                }
                let mut slot = self.snaking_slots.swap_remove(pos);
                slot.texture.set(image, TextureOptions::LINEAR);
                slot.texture
            } else if let Some(stale) = self.entries.iter().position(|e| e.key.object_index == object_index) {
                let mut reused = self.entries.swap_remove(stale);
                reused.texture.set(image, TextureOptions::LINEAR);
                reused.texture
            } else if self.entries.len() >= MAX_STATIC_ENTRIES {
                let oldest = oldest_index(&self.entries);
                let mut reused = self.entries.swap_remove(oldest);
                reused.texture.set(image, TextureOptions::LINEAR);
                reused.texture
            } else {
                painter.ctx().load_texture(format!("slider-body-{object_index}"), image, TextureOptions::LINEAR)
            };
            paint_cached(painter, &texture, preview_rect.min, bbox_rel, alpha);
            self.entries.push(CacheEntry { key, texture, bbox_rel, last_used: tick });
            return;
        }

        // Actively snaking slider: reuse per-object TextureHandle in place (no GPU texture churn).
        if let Some(slot) = self.snaking_slots.iter_mut().find(|e| e.key.object_index == object_index) {
            slot.last_used = tick;
            if slot.key != key {
                let Some((image, bbox_rel)) = rasterize_slider_image(drawn_local, r, preview_size, ppp, SNAKING_MAX_TEX_SIDE, style, &mut self.dist_sq_buf)
                else {
                    return;
                };
                slot.texture.set(image, TextureOptions::LINEAR);
                slot.key = key;
                slot.bbox_rel = bbox_rel;
            }
            paint_cached(painter, &slot.texture, preview_rect.min, slot.bbox_rel, alpha);
            return;
        }

        let Some((image, bbox_rel)) = rasterize_slider_image(drawn_local, r, preview_size, ppp, SNAKING_MAX_TEX_SIDE, style, &mut self.dist_sq_buf) else {
            return;
        };
        let texture = if self.snaking_slots.len() >= MAX_SNAKING_SLOTS {
            let oldest = oldest_index(&self.snaking_slots);
            let mut reused = self.snaking_slots.swap_remove(oldest);
            reused.texture.set(image, TextureOptions::LINEAR);
            reused.texture
        } else {
            painter.ctx().load_texture(format!("slider-snake-{object_index}"), image, TextureOptions::LINEAR)
        };
        paint_cached(painter, &texture, preview_rect.min, bbox_rel, alpha);
        self.snaking_slots.push(CacheEntry { key, texture, bbox_rel, last_used: tick });
    }
}

fn oldest_index(entries: &[CacheEntry]) -> usize {
    entries.iter().enumerate().min_by_key(|(_, e)| e.last_used).map_or(0, |(i, _)| i)
}

fn paint_cached(painter: &egui::Painter, texture: &TextureHandle, origin: Pos2, bbox_rel: Rect, alpha: f64) {
    let screen_bbox = bbox_rel.translate(origin.to_vec2());
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    let tint = Color32::from_white_alpha((alpha.clamp(0.0, 1.0) * 255.0).round() as u8);
    painter.image(texture.id(), screen_bbox, uv, tint);
}

fn quantize_snake(snake: f64, full_length_px: f32) -> u16 {
    if snake >= 0.999 {
        return SNAKE_COMPLETE;
    }
    let steps = (full_length_px.max(2.0) / 2.0).clamp(1.0, 256.0);
    let step = (snake.clamp(0.0, 1.0) * f64::from(steps)).round() as u16;
    step.min(SNAKE_COMPLETE - 1)
}

/// Simplifies a polyline by dropping points `< 0.75 px` apart and near-collinear interior vertices
/// (`< 0.25 px` perpendicular deviation) while preserving endpoints, sharp corners, and hairpins.
pub(crate) fn simplify_polyline(points: &[Pos2]) -> Vec<Pos2> {
    let mut dedup: Vec<Pos2> = Vec::with_capacity(points.len());
    for &p in points {
        if !p.x.is_finite() || !p.y.is_finite() {
            continue;
        }
        if dedup.last().is_none_or(|&prev| prev.distance_sq(p) >= 0.75 * 0.75) {
            dedup.push(p);
        }
    }
    if let Some(&last) = points.iter().rev().find(|p| p.x.is_finite() && p.y.is_finite())
        && dedup.last().is_some_and(|&kept| kept.distance_sq(last) > 1e-4)
    {
        dedup.push(last);
    }
    if dedup.len() <= 2 {
        return dedup;
    }
    // Iterative Ramer-Douglas-Peucker: guarantees every skipped vertex stays within 0.25 px of
    // the simplified polyline (preserving smooth circular/Bezier arcs, hairpins, and closed loops).
    let n = dedup.len();
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0usize, n - 1)];
    const EPS_SQ: f32 = 0.25 * 0.25;
    while let Some((lo, hi)) = stack.pop() {
        if hi <= lo + 1 {
            continue;
        }
        let (a, b) = (dedup[lo], dedup[hi]);
        let (mut best_idx, mut best_d2) = (lo, -1.0_f32);
        for (i, &pt) in dedup.iter().enumerate().take(hi).skip(lo + 1) {
            let d2 = point_to_segment_dist_sq(pt, a, b);
            if d2 > best_d2 {
                best_d2 = d2;
                best_idx = i;
            }
        }
        if best_d2 >= EPS_SQ {
            keep[best_idx] = true;
            stack.push((lo, best_idx));
            stack.push((best_idx, hi));
        }
    }
    dedup.into_iter().zip(keep).filter_map(|(p, k)| k.then_some(p)).collect()
}

#[inline]
fn point_to_segment_dist_sq(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let ab_len_sq = ab.length_sq();
    let t = if ab_len_sq > 1e-6 { ((p - a).dot(ab) / ab_len_sq).clamp(0.0, 1.0) } else { 0.0 };
    let proj = a + ab * t;
    (p - proj).length_sq()
}

/// Rasterizes a slider body via exact per-segment capsule SDF into a viewport-clipped,
/// safely downsampled `ColorImage`, returning `(image, logical_bbox_relative_to_preview_min)`.
pub(crate) fn rasterize_slider_image(
    drawn_local: &[Pos2],
    r: f32,
    preview_size: Vec2,
    ppp: f32,
    max_side: f32,
    style: SliderStyle,
    dist_sq_buf: &mut Vec<f32>,
) -> Option<(ColorImage, Rect)> {
    if !r.is_finite() || r <= 0.0 || !ppp.is_finite() || ppp <= 0.0 || preview_size.x <= 0.0 || preview_size.y <= 0.0 {
        return None;
    }
    let pts_logical = simplify_polyline(drawn_local);
    if pts_logical.is_empty() {
        return None;
    }

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &p in &pts_logical {
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }

    let pad = r + 2.0;
    let raw_bbox = Rect::from_min_max(Pos2::new(min_x - pad, min_y - pad), Pos2::new(max_x + pad, max_y + pad));
    // Intersect with preview bounds (padded by r + 2) so Aspire/off-screen sliders stay bounded and crisp.
    let viewport = Rect::from_min_size(Pos2::ZERO, preview_size).expand(pad);
    let clipped = raw_bbox.intersect(viewport);
    if !clipped.is_positive() {
        return None;
    }

    let max_side = max_side.max(16.0);
    let raw_max = clipped.width().max(clipped.height());
    // Downsample (never crop) when physical size exceeds `max_side`.
    let px_scale = if raw_max * ppp > max_side { max_side / raw_max } else { ppp };
    let w = ((clipped.width() * px_scale).ceil() as usize).clamp(1, max_side as usize);
    let h = ((clipped.height() * px_scale).ceil() as usize).clamp(1, max_side as usize);
    let aligned_bbox = Rect::from_min_size(clipped.min, Vec2::new(w as f32 / px_scale, h as f32 / px_scale));

    let pts: Vec<Pos2> = pts_logical.iter().map(|&p| Pos2::new((p.x - clipped.min.x) * px_scale, (p.y - clipped.min.y) * px_scale)).collect();

    let r_px = r * px_scale;
    let border_logical = (r * 0.14).clamp(1.2, 3.0).min(r * 0.45);
    let inner_r_px = (r_px - border_logical * px_scale).max(0.5);
    let aa = 0.75_f32;
    let outer_px = r_px + aa + 0.5;
    let outer_limit_sq = (r_px + aa) * (r_px + aa);

    let len = w * h;
    dist_sq_buf.resize(len, f32::INFINITY);
    dist_sq_buf.fill(f32::INFINITY);

    if pts.len() == 1 {
        let c = pts[0];
        let x0 = ((c.x - outer_px).floor().max(0.0) as usize).min(w);
        let x1 = ((c.x + outer_px).ceil().max(0.0) as usize).min(w);
        let y0 = ((c.y - outer_px).floor().max(0.0) as usize).min(h);
        let y1 = ((c.y + outer_px).ceil().max(0.0) as usize).min(h);
        for py in y0..y1 {
            let cy = py as f32 + 0.5;
            let dy = cy - c.y;
            let row = py * w;
            for px in x0..x1 {
                let dx = (px as f32 + 0.5) - c.x;
                let d2 = dx * dx + dy * dy;
                let slot = &mut dist_sq_buf[row + px];
                if d2 < *slot {
                    *slot = d2;
                }
            }
        }
    } else {
        for seg in pts.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            let sx0 = a.x.min(b.x) - outer_px;
            let sx1 = a.x.max(b.x) + outer_px;
            let sy0 = a.y.min(b.y) - outer_px;
            let sy1 = a.y.max(b.y) + outer_px;
            if sx1 < 0.0 || sy1 < 0.0 || sx0 > w as f32 || sy0 > h as f32 {
                continue;
            }
            let x0 = (sx0.floor().max(0.0) as usize).min(w);
            let x1 = (sx1.ceil().max(0.0) as usize).min(w);
            let y0 = (sy0.floor().max(0.0) as usize).min(h);
            let y1 = (sy1.ceil().max(0.0) as usize).min(h);
            for py in y0..y1 {
                let cy = py as f32 + 0.5;
                let row = py * w;
                for px in x0..x1 {
                    let p = Pos2::new(px as f32 + 0.5, cy);
                    let d2 = point_to_segment_dist_sq(p, a, b);
                    let slot = &mut dist_sq_buf[row + px];
                    if d2 < *slot {
                        *slot = d2;
                    }
                }
            }
        }
    }

    let (br, bg, bb, ba) = (f32::from(style.border.r()), f32::from(style.border.g()), f32::from(style.border.b()), 0.94_f32);
    let (tr, tg, tb, ta) = (f32::from(style.track.r()), f32::from(style.track.g()), f32::from(style.track.b()), 0.78_f32);

    let mut pixels = vec![Color32::TRANSPARENT; len];
    for (idx, &d2) in dist_sq_buf.iter().enumerate() {
        if d2 >= outer_limit_sq {
            continue;
        }
        let d = d2.sqrt();
        let outer_cov = ((r_px + aa - d) / (2.0 * aa)).clamp(0.0, 1.0);
        if outer_cov <= 0.0 {
            continue;
        }
        // Straight-alpha blend across the inner border transition avoids premultiplied dark halos.
        let t_border = ((d - (inner_r_px - aa)) / (2.0 * aa)).clamp(0.0, 1.0);
        let norm = (d / inner_r_px.max(1e-3)).clamp(0.0, 1.0);
        let shade = 0.80 + 0.30 * (1.0 - norm);
        let (cr, cg, cb) = ((tr * shade).min(255.0), (tg * shade).min(255.0), (tb * shade).min(255.0));

        let rr = cr + (br - cr) * t_border;
        let gg = cg + (bg - cg) * t_border;
        let bb_out = cb + (bb - cb) * t_border;
        let aa_out = (ta + (ba - ta) * t_border) * outer_cov;

        pixels[idx] = Color32::from_rgba_unmultiplied(
            rr.round().clamp(0.0, 255.0) as u8,
            gg.round().clamp(0.0, 255.0) as u8,
            bb_out.round().clamp(0.0, 255.0) as u8,
            (aa_out * 255.0).round().clamp(0.0, 255.0) as u8,
        );
    }

    Some((ColorImage { size: [w, h], source_size: Vec2::new(w as f32, h as f32), pixels }, aligned_bbox))
}

/// Builds a 4-vertex / 2-triangle rotated textured quad centered on `centre`, rotated by `angle` radians.
/// Standard osu! `reversearrow.png` points right (`0 rad`), matching `arrows_shown`'s tangent angle.
pub fn rotated_sprite_mesh(tex_id: TextureId, centre: Pos2, size: Vec2, angle: f32, tint: Color32) -> Mesh {
    let (sin, cos) = angle.sin_cos();
    let half = size * 0.5;
    let rot = |dx: f32, dy: f32| Pos2::new(centre.x + dx * cos - dy * sin, centre.y + dx * sin + dy * cos);
    let mut mesh = Mesh::with_texture(tex_id);
    mesh.vertices.extend_from_slice(&[
        Vertex { pos: rot(-half.x, -half.y), uv: Pos2::new(0.0, 0.0), color: tint },
        Vertex { pos: rot(half.x, -half.y), uv: Pos2::new(1.0, 0.0), color: tint },
        Vertex { pos: rot(half.x, half.y), uv: Pos2::new(1.0, 1.0), color: tint },
        Vertex { pos: rot(-half.x, half.y), uv: Pos2::new(0.0, 1.0), color: tint },
    ]);
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    mesh
}

/// Default osu!-style dark slider track tint derived from the object's combo colour when a skin
/// provides no `SliderTrackOverride`.
pub fn default_track_colour(combo: Color32) -> Color32 {
    let mix = |c: u8| (18.0 + f32::from(c) * 0.24).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(mix(combo.r()), mix(combo.g()), mix(combo.b()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_alpha(img: &ColorImage, bbox: Rect, pt: Pos2) -> u8 {
        let u = (pt.x - bbox.min.x) / bbox.width();
        let v = (pt.y - bbox.min.y) / bbox.height();
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return 0;
        }
        let px = ((u * img.size[0] as f32).floor() as usize).min(img.size[0] - 1);
        let py = ((v * img.size[1] as f32).floor() as usize).min(img.size[1] - 1);
        img.pixels[py * img.size[0] + px].a()
    }

    #[test]
    fn sharp_90_and_170_degree_red_anchor_corners_are_smoothly_rounded_never_clipped() {
        let style = SliderStyle { border: Color32::WHITE, track: Color32::from_rgb(32, 32, 38) };
        let preview = Vec2::new(320.0, 240.0);
        let r = 18.0_f32;
        let mut buf = Vec::new();

        // 1) Sharp 90-degree corner at (120, 120): outer bisector points toward (+1, -1) / sqrt(2).
        let corner_90 = [Pos2::new(60.0, 120.0), Pos2::new(120.0, 120.0), Pos2::new(120.0, 180.0)];
        let (img, bbox) = rasterize_slider_image(&corner_90, r, preview, 1.0, STATIC_MAX_TEX_SIDE, style, &mut buf).unwrap();
        let inv_sqrt2 = std::f32::consts::FRAC_1_SQRT_2;
        let outer_bisector = Pos2::new(120.0 + (r - 1.5) * inv_sqrt2, 120.0 - (r - 1.5) * inv_sqrt2);
        assert!(sample_alpha(&img, bbox, outer_bisector) > 180, "90-degree outer rounded corner must not be clipped");
        let outside = Pos2::new(120.0 + (r + 3.0) * inv_sqrt2, 120.0 - (r + 3.0) * inv_sqrt2);
        assert_eq!(sample_alpha(&img, bbox, outside), 0, "pixels outside r + aa stay transparent");

        // 2) Extreme 170-degree hairpin bend at (160, 100): apex must remain fully rounded along +X.
        let hairpin = [Pos2::new(80.0, 92.0), Pos2::new(160.0, 100.0), Pos2::new(80.0, 108.0)];
        let (img_h, bbox_h) = rasterize_slider_image(&hairpin, r, preview, 1.0, STATIC_MAX_TEX_SIDE, style, &mut buf).unwrap();
        assert!(sample_alpha(&img_h, bbox_h, Pos2::new(160.0 + r - 1.5, 100.0)) > 180, "170-degree hairpin apex must stay rounded");
        // Verify crossing/overlapping interior never double-blends above normal track opacity.
        let center_a = sample_alpha(&img_h, bbox_h, Pos2::new(150.0, 100.0));
        assert!((190..=210).contains(&center_a), "interior track alpha must stay uniform (~199), got {center_a}");
    }

    #[test]
    fn zero_length_one_point_slider_renders_clean_circle() {
        let style = SliderStyle { border: Color32::WHITE, track: Color32::from_rgb(20, 20, 24) };
        let mut buf = Vec::new();
        let (img, bbox) = rasterize_slider_image(&[Pos2::new(80.0, 80.0)], 14.0, Vec2::new(200.0, 150.0), 1.0, STATIC_MAX_TEX_SIDE, style, &mut buf).unwrap();
        assert!(sample_alpha(&img, bbox, Pos2::new(80.0, 80.0)) > 180);
        assert!(sample_alpha(&img, bbox, Pos2::new(80.0 + 12.5, 80.0)) > 180);
        assert_eq!(sample_alpha(&img, bbox, Pos2::new(80.0 + 18.0, 80.0)), 0);
    }

    #[test]
    fn oversized_slider_downsamples_instead_of_cropping_and_aspire_slider_clips_to_viewport() {
        let style = SliderStyle { border: Color32::WHITE, track: Color32::from_rgb(30, 30, 40) };
        let mut buf = Vec::new();

        // 1200 px wide slider in a 1400x1050 preview: texture capped <= 512 px, both head & tail present.
        let wide = [Pos2::new(60.0, 200.0), Pos2::new(1260.0, 200.0)];
        let (img, bbox) = rasterize_slider_image(&wide, 24.0, Vec2::new(1400.0, 1050.0), 1.0, STATIC_MAX_TEX_SIDE, style, &mut buf).unwrap();
        assert!(img.size[0] <= 512 && img.size[1] <= 512, "texture size {:?} must stay <= 512", img.size);
        assert!(sample_alpha(&img, bbox, Pos2::new(60.0, 200.0)) > 180, "head preserved after downsampling");
        assert!(sample_alpha(&img, bbox, Pos2::new(1260.0, 200.0)) > 180, "tail preserved after downsampling (not cropped)");

        // Aspire slider extending to x = 50_000 in a 560x420 preview: clipped to viewport, crisp inside playfield.
        let aspire = [Pos2::new(100.0, 200.0), Pos2::new(50_000.0, 200.0)];
        let (img_a, bbox_a) = rasterize_slider_image(&aspire, 20.0, Vec2::new(560.0, 420.0), 1.0, STATIC_MAX_TEX_SIDE, style, &mut buf).unwrap();
        assert!(img_a.size[0] <= 512 && img_a.size[1] <= 512);
        assert!(bbox_a.right() <= 560.0 + 24.0, "Aspire slider clipped to viewport: {bbox_a:?}");
        assert!(sample_alpha(&img_a, bbox_a, Pos2::new(100.0, 200.0)) > 180, "visible head stays crisp");
        assert!(sample_alpha(&img_a, bbox_a, Pos2::new(400.0, 200.0)) > 180, "visible span stays crisp");
    }

    #[test]
    fn rotated_sprite_mesh_rotates_corners_at_0_90_and_180_degrees() {
        let centre = Pos2::new(100.0, 50.0);
        let size = Vec2::new(20.0, 10.0);
        // 0 rad: top-right corner is (+10, -5).
        let m0 = rotated_sprite_mesh(TextureId::default(), centre, size, 0.0, Color32::WHITE);
        assert!((m0.vertices[1].pos - Pos2::new(110.0, 45.0)).length() < 1e-4);
        // PI/2 rad (90 deg clockwise in screen Y-down): (+10, -5) -> (+5, +10).
        let m90 = rotated_sprite_mesh(TextureId::default(), centre, size, std::f32::consts::FRAC_PI_2, Color32::WHITE);
        assert!((m90.vertices[1].pos - Pos2::new(105.0, 60.0)).length() < 1e-4);
        // PI rad (180 deg): (+10, -5) -> (-10, +5).
        let m180 = rotated_sprite_mesh(TextureId::default(), centre, size, std::f32::consts::PI, Color32::WHITE);
        assert!((m180.vertices[1].pos - Pos2::new(90.0, 55.0)).length() < 1e-4);
    }

    #[test]
    fn lru_cache_caps_at_32_textures_and_invalidates_on_model_scale_or_skin_change() {
        let ctx = egui::Context::default();
        let mut cache = SliderRenderCache::default();
        let model_a = (PathBuf::from("a.osu"), 1);
        let model_b = (PathBuf::from("b.osu"), 1);
        let preview_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(320.0, 240.0));
        let style = SliderStyle { border: Color32::WHITE, track: Color32::from_rgb(24, 24, 28) };
        let path = [Pos2::new(40.0, 40.0), Pos2::new(140.0, 40.0)];

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter_at(preview_rect);
            for i in 0..40 {
                cache.paint(&painter, &model_a, i, preview_rect, 0.5, &path, 16.0, 1.0, 100.0, style, 1.0);
            }
            for i in 0..12 {
                cache.paint(&painter, &model_a, 100 + i, preview_rect, 0.5, &path, 16.0, 0.4, 100.0, style, 1.0);
            }
            assert!(cache.texture_count() <= MAX_STATIC_ENTRIES + MAX_SNAKING_SLOTS, "cache exceeded 32: {}", cache.texture_count());
            assert_eq!(cache.entries.len(), MAX_STATIC_ENTRIES);
            assert_eq!(cache.snaking_slots.len(), MAX_SNAKING_SLOTS);

            // Model change clears cache cleanly.
            cache.sync_context(&model_b, 0.5, 1.0, preview_rect.size());
            assert_eq!(cache.texture_count(), 0);

            // Populate 1 entry, then verify scale change clears cache.
            cache.paint(&painter, &model_b, 0, preview_rect, 0.5, &path, 16.0, 1.0, 100.0, style, 1.0);
            assert_eq!(cache.texture_count(), 1);
            cache.sync_context(&model_b, 0.8, 1.0, preview_rect.size());
            assert_eq!(cache.texture_count(), 0);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn snaking_sliders_completing_into_full_static_cache_never_exceed_cap() {
        let ctx = egui::Context::default();
        let mut cache = SliderRenderCache::default();
        let model = (PathBuf::from("map.osu"), 1);
        let preview_rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(320.0, 240.0));
        let style_a = SliderStyle { border: Color32::WHITE, track: Color32::from_rgb(24, 24, 28) };
        let style_b = SliderStyle { border: Color32::from_rgb(255, 80, 80), track: Color32::from_rgb(40, 10, 10) };
        let path = [Pos2::new(40.0, 40.0), Pos2::new(140.0, 40.0)];

        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter_at(preview_rect);
            // Simulate realistic playback: 45 sliders each snake first, then complete.
            for i in 0..45 {
                cache.paint(&painter, &model, i, preview_rect, 0.5, &path, 16.0, 0.4, 100.0, style_a, 1.0);
                cache.paint(&painter, &model, i, preview_rect, 0.5, &path, 16.0, 1.0, 100.0, style_a, 1.0);
                assert!(cache.entries.len() <= MAX_STATIC_ENTRIES, "static cache leaked past {MAX_STATIC_ENTRIES} at slider {i}: got {}", cache.entries.len());
                assert!(cache.texture_count() <= MAX_STATIC_ENTRIES + MAX_SNAKING_SLOTS);
            }
            // Skin style change for an already-cached slider reuses its slot without duplicating object_index.
            let cached_id = cache.entries[0].key.object_index;
            let count_before = cache.entries.len();
            cache.paint(&painter, &model, cached_id, preview_rect, 0.5, &path, 16.0, 1.0, 100.0, style_b, 1.0);
            assert_eq!(cache.entries.len(), count_before);
            assert_eq!(cache.entries.iter().filter(|e| e.key.object_index == cached_id).count(), 1);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn simplify_polyline_preserves_smooth_arc_within_tolerance_and_keeps_hairpins() {
        // Dense quarter-circle arc (R = 100 px, 1 px step > 0.75 px dedup): every original point
        // must stay within <= 0.25 px of the simplified polyline (greedy collinear checks flatten this > 3 px).
        let r = 100.0_f32;
        let arc: Vec<Pos2> = (0..=157)
            .map(|i| {
                let theta = i as f32 * 0.01;
                Pos2::new(r * theta.cos(), r * theta.sin())
            })
            .collect();
        let simplified = simplify_polyline(&arc);
        assert!(simplified.len() >= 6 && simplified.len() < arc.len(), "expected compact accurate arc, got {} points", simplified.len());
        let mut max_err = 0.0_f32;
        for &p in &arc {
            let best_d2 = simplified.windows(2).map(|seg| point_to_segment_dist_sq(p, seg[0], seg[1])).fold(f32::INFINITY, f32::min);
            max_err = max_err.max(best_d2.sqrt());
        }
        assert!(max_err <= 0.26, "smooth circular arc flattened by {max_err:.3} px (> 0.25 px tolerance)");

        // Hairpin and closed loop must retain their apex / loop geometry.
        let hairpin = [Pos2::new(0.0, 0.0), Pos2::new(100.0, 0.0), Pos2::new(0.0, 4.0)];
        assert_eq!(simplify_polyline(&hairpin).len(), 3);
        let closed_loop = [Pos2::new(0.0, 0.0), Pos2::new(40.0, 0.0), Pos2::new(40.0, 40.0), Pos2::new(0.0, 40.0), Pos2::new(0.0, 0.0)];
        assert_eq!(simplify_polyline(&closed_loop).len(), 5);
    }
}
