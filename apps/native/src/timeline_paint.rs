//! High-throughput batched `egui::Mesh` painters for the timeline canvas (`FIX-11`).
//!
//! Batches all visible hit diamond fills into a single `egui::Mesh` (zero per-hit `Vec`
//! allocations) and all visible waveform peak/RMS/clip bars into a single `egui::Mesh`
//! driven by power-of-2 `WaveMipmap` LOD queries.

use crate::wave::WaveMipmap;
use dawsu_application::WaveBin;
use eframe::egui::{self, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, epaint::Vertex};

/// Appends an axis-aligned solid rectangle (4 vertices, 6 indices) to `mesh`.
#[inline]
pub fn push_quad(mesh: &mut Mesh, rect: Rect, color: Color32) {
    let Ok(base) = u32::try_from(mesh.vertices.len()) else { return };
    if base > u32::MAX - 4 {
        return;
    }
    let uv = Pos2::ZERO;
    mesh.vertices.push(Vertex { pos: rect.left_top(), uv, color });
    mesh.vertices.push(Vertex { pos: rect.right_top(), uv, color });
    mesh.vertices.push(Vertex { pos: rect.right_bottom(), uv, color });
    mesh.vertices.push(Vertex { pos: rect.left_bottom(), uv, color });
    mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// A hit diamond's half-width in px: 8 px when zoomed out, growing with zoom up to 14 px (FIX-07).
pub fn hit_diamond_radius(ms_per_px: f64) -> f32 {
    (8.0 * (5.0 / ms_per_px.max(f64::EPSILON)).sqrt()).clamp(8.0, 14.0) as f32
}

/// How far from a hit, in ms, a press or hover still lands on it: the diamond plus 2 px.
pub fn hit_reach_ms(ms_per_px: f64) -> f64 {
    (f64::from(hit_diamond_radius(ms_per_px)) + 2.0) * ms_per_px
}

/// Batches all visible hit diamond fills across lanes into one `egui::Mesh` while
/// deferring stroked outlines (selected / problem hits) to minimal closed lines.
pub struct DiamondBatch {
    fills: Mesh,
    strokes: Vec<([Pos2; 4], Stroke)>,
}

impl DiamondBatch {
    pub fn with_capacity(estimated_hits: usize) -> Self {
        let mut fills = Mesh::default();
        fills.vertices.reserve(estimated_hits.saturating_mul(4));
        fills.indices.reserve(estimated_hits.saturating_mul(6));
        Self { fills, strokes: Vec::new() }
    }

    /// Pushes one diamond centered at `(cx, cy)` with half-width `rx` and half-height `ry`.
    #[inline]
    pub fn push(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, fill: Color32, stroke: Stroke) {
        let top = Pos2::new(cx, cy - ry);
        let right = Pos2::new(cx + rx, cy);
        let bottom = Pos2::new(cx, cy + ry);
        let left = Pos2::new(cx - rx, cy);
        let Ok(base) = u32::try_from(self.fills.vertices.len()) else { return };
        if base > u32::MAX - 4 {
            return;
        }
        let uv = Pos2::ZERO;
        self.fills.vertices.push(Vertex { pos: top, uv, color: fill });
        self.fills.vertices.push(Vertex { pos: right, uv, color: fill });
        self.fills.vertices.push(Vertex { pos: bottom, uv, color: fill });
        self.fills.vertices.push(Vertex { pos: left, uv, color: fill });
        self.fills.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        if stroke != Stroke::NONE && stroke.width > 0.0 {
            self.strokes.push(([top, right, bottom, left], stroke));
        }
    }

    /// Submits the batched fill mesh, then every outline as one anti-aliased mesh (P2-05: one shape
    /// instead of a `closed_line` per selected or problem hit).
    pub fn finish(self, painter: &Painter) {
        if !self.fills.vertices.is_empty() {
            painter.add(Shape::mesh(self.fills));
        }
        if !self.strokes.is_empty() {
            let feathering = 1.0 / painter.ctx().pixels_per_point();
            let (mut outlines, mut path) = (Mesh::default(), egui::epaint::tessellator::Path::default());
            for (pts, stroke) in &self.strokes {
                path.clear();
                path.add_line_loop(pts);
                path.stroke_closed(feathering, &(*stroke).into(), &mut outlines);
            }
            painter.add(Shape::mesh(outlines));
        }
    }

    /// The fill corners pushed so far, four per diamond (top, right, bottom, left).
    #[cfg(test)]
    pub fn fill_positions(&self) -> Vec<Pos2> {
        self.fills.vertices.iter().map(|v| v.pos).collect()
    }
}

/// Paints the Song row waveform into a single batched `egui::Mesh` using `WaveMipmap` LOD.
#[allow(clippy::too_many_arguments)]
pub fn paint_waveform_lod(
    painter: &Painter,
    song_row: Rect,
    time_left: f32,
    width: f32,
    start_ms: f64,
    ms_per_px: f64,
    duration_ms: f64,
    offset_ms: f64,
    bins: &[WaveBin],
    mipmap: &WaveMipmap,
    clip_red: Color32,
) {
    if duration_ms <= 0.0 || bins.is_empty() || width <= 0.0 {
        return;
    }
    let bins_per_ms = bins.len() as f64 / duration_ms;
    let mid = song_row.center().y;
    let height = song_row.height() / 2.0;
    let cols = width.ceil() as usize;
    let mut mesh = Mesh::default();
    mesh.vertices.reserve(cols.saturating_mul(8));
    mesh.indices.reserve(cols.saturating_mul(12));
    let rms_color = Color32::from_white_alpha(51);

    for column in 0..cols {
        let t0 = start_ms + f64::from(column as f32) * ms_per_px - offset_ms;
        if t0 + ms_per_px < 0.0 {
            continue;
        }
        let a = (t0 * bins_per_ms).floor().max(0.0) as usize;
        if a >= bins.len() {
            break;
        }
        let b = (((t0 + ms_per_px) * bins_per_ms).ceil() as usize)
            .max(a + 1)
            .min(bins.len());
        let Some(c) = mipmap.column_range(bins, a, b, height) else {
            continue;
        };
        let x = time_left + column as f32;
        push_quad(
            &mut mesh,
            Rect::from_min_size(Pos2::new(x, mid - c.peak_l), egui::vec2(1.0, (c.peak_l + c.peak_r).max(1.0))),
            c.colour,
        );
        if c.rms_l + c.rms_r >= 1.5 {
            push_quad(
                &mut mesh,
                Rect::from_min_size(Pos2::new(x, mid - c.rms_l), egui::vec2(1.0, c.rms_l + c.rms_r)),
                rms_color,
            );
        }
        if c.clipped {
            push_quad(
                &mut mesh,
                Rect::from_min_size(Pos2::new(x, (mid - c.peak_l).max(song_row.top())), egui::vec2(1.0, 2.0)),
                clip_red,
            );
            push_quad(
                &mut mesh,
                Rect::from_min_size(Pos2::new(x, (mid + c.peak_r - 2.0).min(song_row.bottom() - 2.0)), egui::vec2(1.0, 2.0)),
                clip_red,
            );
        }
    }
    if !mesh.vertices.is_empty() {
        painter.with_clip_rect(song_row).add(Shape::mesh(mesh));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wave::{WaveMipmap, column};

    #[test]
    fn diamond_batch_packs_four_vertices_and_six_indices_per_hit() {
        let mut batch = DiamondBatch::with_capacity(4);
        batch.push(10.0, 20.0, 8.0, 8.0, Color32::RED, Stroke::NONE);
        batch.push(30.0, 20.0, 8.0, 8.0, Color32::GREEN, Stroke::new(2.0, Color32::WHITE));
        assert_eq!(batch.fills.vertices.len(), 8);
        assert_eq!(batch.fills.indices.len(), 12);
        assert_eq!(batch.strokes.len(), 1);
    }

    #[test]
    fn hit_diamonds_grow_with_zoom_within_bounds() {
        assert_eq!(hit_diamond_radius(5.0), 8.0, "default zoom keeps the 8 px diamond");
        assert_eq!(hit_diamond_radius(50.0), 8.0, "zoomed out never shrinks below 8 px");
        assert!(hit_diamond_radius(2.0) > 10.0, "zoomed in grows");
        assert_eq!(hit_diamond_radius(0.1), 14.0, "capped at 14 px");
        assert_eq!(hit_reach_ms(5.0), 50.0, "8 px + 2 px at 5 ms/px");
    }

    #[test]
    fn wave_mipmap_matches_exact_column_reduction_across_zoom_ranges() {
        let bins: Vec<WaveBin> = (0..1024)
            .map(|i| {
                let phase = i as f32 / 1024.0;
                WaveBin {
                    peak: (phase * 0.9).min(1.0),
                    true_peak: (phase * 0.9).min(1.0),
                    amp_l: (phase * 0.85).min(1.0),
                    amp_r: ((1.0 - phase) * 0.8).min(1.0),
                    low: 0.2 + 0.5 * phase,
                    mid: 0.3,
                    high: 0.5 - 0.3 * phase,
                }
            })
            .collect();
        let mip = WaveMipmap::build(&bins);
        for (a, b) in [(0, 1), (0, 3), (3, 19), (7, 250), (0, 1024), (113, 889)] {
            let exact = column(&bins[a..b], 40.0).unwrap();
            let lod = mip.column_range(&bins, a, b, 40.0).unwrap();
            assert!((exact.peak_l - lod.peak_l).abs() < 1e-4, "peak_l mismatch on {a}..{b}");
            assert!((exact.peak_r - lod.peak_r).abs() < 1e-4, "peak_r mismatch on {a}..{b}");
            assert!((exact.rms_l - lod.rms_l).abs() < 1e-3, "rms_l mismatch on {a}..{b}");
            assert!((exact.rms_r - lod.rms_r).abs() < 1e-3, "rms_r mismatch on {a}..{b}");
            assert_eq!(exact.colour, lod.colour, "colour mismatch on {a}..{b}");
            assert_eq!(exact.clipped, lod.clipped, "clipped mismatch on {a}..{b}");
        }
    }
}
