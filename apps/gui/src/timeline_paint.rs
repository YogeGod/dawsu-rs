//! High-throughput batched `egui::Mesh` painters for the timeline canvas.

#[path = "drum_guides.rs"]
pub(crate) mod drum_guides;
use crate::wave::WaveMipmap;
use dawsu_application::WaveBin;
use drum_guides::Guides;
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

/// Cubase Drum Editor at 100%: 21 pixels from tip to tip, including the center
/// pixel. Only short lanes reduce it. Horizontal zoom changes spacing alone.
pub fn hit_diamond_radius(row_h: f32) -> f32 {
    ((row_h * 0.5).floor() - 2.).clamp(3., 10.)
}

/// How far from a hit, in ms, a press or hover still lands on it: the diamond plus 2 px.
pub fn hit_reach_ms(row_h: f32, ms_per_px: f64) -> f64 {
    (f64::from(hit_diamond_radius(row_h)) + 2.0) * ms_per_px
}

/// Batches all visible hit diamond fills across lanes into one `egui::Mesh` while
/// deferring stroked outlines (selected / problem hits) to minimal closed lines.
pub struct DiamondBatch {
    fills: Mesh,
    strokes: Vec<([Pos2; 4], Stroke)>,
    pixels_per_point: f32,
}

impl DiamondBatch {
    pub fn with_capacity(estimated_hits: usize) -> Self {
        let mut fills = Mesh::default();
        fills.vertices.reserve(estimated_hits.saturating_mul(4));
        fills.indices.reserve(estimated_hits.saturating_mul(6));
        Self { fills, strokes: Vec::new(), pixels_per_point: 1. }
    }

    pub fn for_grid(estimated_hits: usize, painter: &Painter) -> Self {
        Self { pixels_per_point: painter.pixels_per_point(), ..Self::with_capacity(estimated_hits) }
    }

    pub fn grid_center(&self, x: f32) -> f32 {
        crate::grid::line_center(x, self.pixels_per_point)
    }

    /// Keep a resting hit and its one-point black edge together, even in overlapping rolls.
    /// At 1x the diagonal is solid black with 29% coverage one pixel to either side.
    /// Cutting the feather short at the four tips gives their inner pixels 50% coverage.
    pub fn outlined(&mut self, x: f32, y: f32, radius: f32, fill: Color32) {
        let mesh = &mut self.fills;
        let Ok(base) = u32::try_from(mesh.vertices.len()) else { return };
        if base > u32::MAX - 20 {
            return;
        }
        let centre = egui::pos2(x, y);
        let r = radius.round().max(3.0);
        let axes = [egui::vec2(0., -1.), egui::Vec2::X, egui::Vec2::Y, -egui::Vec2::X];
        let black = Color32::from_black_alpha(fill.a());
        for axis in axes {
            mesh.colored_vertex(centre + axis * r, black);
        }
        // Two octagons, sharing the black diamond between them. The outer one fades
        // to the lane, the inner one into the original note colour.
        let half = std::f32::consts::FRAC_1_SQRT_2;
        for (along, across, ink) in [(r + half, half, Color32::TRANSPARENT), (r - 2., 2. - 2. * half, fill)] {
            for i in 0..4 {
                let a = axes[i];
                let b = axes[(i + 1) % 4];
                let start = mesh.vertices.len() as u32;
                let tip = base + i as u32;
                let next = base + ((i + 1) % 4) as u32;
                let prev = if i == 0 { start + 7 } else { start - 1 };
                mesh.colored_vertex(centre + a * along + b * across, ink);
                mesh.colored_vertex(centre + b * along + a * across, ink);
                mesh.indices.extend_from_slice(&[tip, prev, start, tip, start, start + 1, tip, start + 1, next]);
            }
        }
        let inside = base + 12;
        for i in 1..7 {
            mesh.indices.extend_from_slice(&[inside, inside + i, inside + i + 1]);
        }
    }

    /// Keep the Lane color meter inside the black edge on short rows.
    pub fn inset_volume(&mut self, x: f32, y: f32, volume: i32) {
        let track = Rect::from_center_size(egui::pos2(x, y), egui::vec2(9., 3.));
        push_quad(&mut self.fills, track, Color32::from_black_alpha(180));
        let mut fill = track.shrink(1.);
        fill.set_width((fill.width() * volume.clamp(0, 100) as f32 / 100.).max(1.));
        push_quad(&mut self.fills, fill, crate::event_color::volume_meter_fill());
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

    /// Submits the batched fill mesh, then every outline as one anti-aliased mesh.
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

/// The Song row waveform as band bars in one batched `egui::Mesh` (`WaveMipmap` LOD), the fallback
/// of `paint_song_wave` while its levels build. `gain` is the vertical zoom (0.25x-8x): the
/// amplitude scales, peaks past the row are cut at its edge. Discrete drum transients receive one
/// crisp instrument-colored vertical line clipped strictly inside `song_row`.
#[allow(clippy::too_many_arguments)]
pub fn paint_waveform_lod_gain(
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
    gain: f32,
) {
    if duration_ms <= 0.0 || bins.is_empty() || width <= 0.0 {
        return;
    }
    let bins_per_ms = bins.len() as f64 / duration_ms;
    let mid = song_row.center().y;
    let half = song_row.height() / 2.0;
    let height = half * dawsu_application::wave_gain::clamp(gain);
    // Lock waveform sampling columns to integer multiples of `ms_per_px` in song time so scrolling
    // glides sub-pixel smoothly instead of re-binning and shimmering every frame.
    let view_audio_start = start_ms - offset_ms;
    let aligned_start = (view_audio_start / ms_per_px).floor() * ms_per_px;
    let sub_px = ((aligned_start - view_audio_start) / ms_per_px) as f32;
    let cols = width.ceil() as usize + 2;
    let mut mesh = Mesh::default();
    mesh.vertices.reserve(cols.saturating_mul(8));
    mesh.indices.reserve(cols.saturating_mul(12));
    let rms_color = Color32::from_white_alpha(51);

    for column in 0..cols {
        let t0 = aligned_start + column as f64 * ms_per_px;
        if t0 + ms_per_px < 0.0 {
            continue;
        }
        let a = (t0 * bins_per_ms).floor().max(0.0) as usize;
        if a >= bins.len() {
            break;
        }
        let b = (((t0 + ms_per_px) * bins_per_ms).ceil() as usize).max(a + 1).min(bins.len());
        let Some(mut c) = mipmap.column_range(bins, a, b, height) else {
            continue;
        };
        let x = time_left + sub_px + column as f32;
        // Peaks past the row are cut at its edge (the clip rect), so the clip caps sit there too.
        c.peak_l = c.peak_l.min(half);
        c.peak_r = c.peak_r.min(half);
        c.rms_l = c.rms_l.min(half);
        c.rms_r = c.rms_r.min(half);
        let top = (mid - c.peak_l).max(song_row.top());
        let bottom = (mid + c.peak_r).min(song_row.bottom());
        push_quad(&mut mesh, Rect::from_min_size(Pos2::new(x, mid - c.peak_l), egui::vec2(1.0, (c.peak_l + c.peak_r).max(1.0))), c.colour);
        if c.rms_l + c.rms_r >= 1.5 {
            push_quad(&mut mesh, Rect::from_min_size(Pos2::new(x, mid - c.rms_l), egui::vec2(1.0, c.rms_l + c.rms_r)), rms_color);
        }
        if c.clipped {
            push_quad(&mut mesh, Rect::from_min_size(Pos2::new(x, top), egui::vec2(1.0, 2.0)), clip_red);
            push_quad(&mut mesh, Rect::from_min_size(Pos2::new(x, (bottom - 2.0).max(song_row.top())), egui::vec2(1.0, 2.0)), clip_red);
        }
    }
    let clipped = painter.with_clip_rect(song_row);
    if !mesh.vertices.is_empty() {
        clipped.add(Shape::mesh(mesh));
    }
    paint_song_transients(&clipped, song_row, time_left, width, start_ms, ms_per_px, duration_ms, offset_ms, mipmap, gain);
}

/// The timeline's cached band mipmap: the bins' address, length and fingerprint, and the mipmap.
pub type WaveMipmapSlot = Option<(usize, usize, u64, WaveMipmap)>;

/// The Song row waveform of `app`'s active audio (the song, or the drum stem while it plays),
/// when `show` is on: `x_span` is the time area's left edge and width, `view_span` the view
/// start, ms per pixel and the song length. It rebuilds the band mipmap in `slot` only when the
/// bins change, and drops it when there are none.
#[allow(clippy::too_many_arguments)]
pub fn paint_song_row_wave(
    painter: &Painter,
    song_row: Rect,
    x_span: (f32, f32),
    view_span: (f64, f64, f64),
    show: bool,
    app: &dawsu_application::Application,
    slot: &mut WaveMipmapSlot,
    clip_red: Color32,
) {
    let bins = app.active_waveform();
    let (start_ms, ms_per_px, duration_ms) = view_span;
    if bins.is_empty() {
        *slot = None;
        return;
    }
    if !show || duration_ms <= 0.0 {
        return;
    }
    let key = (bins.as_ptr() as usize, bins.len(), crate::wave::wave_fingerprint(bins));
    if slot.as_ref().is_none_or(|(p, l, fp, _)| (*p, *l, *fp) != key) {
        let mut mipmap = WaveMipmap::build(bins);
        if let Some(levels) = app.active_wave_levels() {
            mipmap.refine_attacks(levels);
        }
        *slot = Some((key.0, key.1, key.2, mipmap));
    }
    if let Some((_, _, _, mipmap)) = slot.as_mut() {
        drum_guides::sync_stem(app, painter, song_row, mipmap);
        let levels = app.active_wave_levels();
        paint_song_wave(
            painter,
            song_row,
            x_span.0,
            x_span.1,
            start_ms,
            ms_per_px,
            duration_ms,
            app.song_offset(),
            bins,
            mipmap,
            levels,
            clip_red,
            app.wave_gain(),
        );
    }
}

/// Paints the Song row waveform in the sample browser's Cubase-style look: the true min/max of each
/// pixel column as a light peak band, a stronger RMS core, light outlines and a flat line where the
/// song is silent. Each column takes its drum color (kick, snare, hats) from `bins`, onset columns
/// are brighter and clipped columns get red caps. `gain` is the vertical zoom (0.25x-8x). Without
/// `levels` (still building) it paints the band bars of `paint_waveform_lod_gain`.
#[allow(clippy::too_many_arguments)]
pub fn paint_song_wave(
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
    levels: Option<&dawsu_application::WaveLevels>,
    clip_red: Color32,
    gain: f32,
) {
    let Some(levels) = levels.filter(|l| !l.levels.is_empty()) else {
        paint_waveform_lod_gain(painter, song_row, time_left, width, start_ms, ms_per_px, duration_ms, offset_ms, bins, mipmap, clip_red, gain);
        return;
    };
    // Objects can extend beyond the end of the audio. The bands belong to the clip.
    let duration_ms = levels.duration_ms;
    if duration_ms <= 0.0 || bins.is_empty() || width <= 0.0 {
        return;
    }
    let gain = dawsu_application::wave_gain::clamp(gain);
    let mid = song_row.center().y;
    let half = (song_row.height() / 2.0 - 1.0).max(1.0);
    let bins_per_ms = bins.len() as f64 / duration_ms;
    // Anchor sample columns to world-time multiples of `ms_per_px` so scrolling translates the
    // exact same peaks sub-pixel smoothly without boiling or frame-to-frame choppiness.
    let view_audio_start = start_ms - offset_ms;
    let aligned_start = (view_audio_start / ms_per_px).floor() * ms_per_px;
    let sub_px = ((aligned_start - view_audio_start) / ms_per_px) as f32;
    let cols = width.ceil() as usize + 2;
    let pixels = levels.pixels(aligned_start, ms_per_px, cols);
    let (mut xs, mut shown, mut colors) = (Vec::with_capacity(pixels.len()), Vec::with_capacity(pixels.len()), Vec::with_capacity(pixels.len()));
    let mut caps = Mesh::default();
    let fallback = crate::wave::drum_colors()[0];
    // Keep a quiet overview at rest. Hover reveals the original frequency colours.
    let detail = painter.ctx().input(|i| i.pointer.hover_pos().is_some_and(|p| song_row.contains(p)));
    // Keep sample clipping and transient detail available at full contrast on hover.
    let clip_red = if detail { clip_red } else { clip_red.gamma_multiply(0.52) };
    for (column, px) in pixels.iter().enumerate() {
        let Some(px) = *px else { continue };
        let t0 = aligned_start + column as f64 * ms_per_px;
        let a = ((t0 * bins_per_ms).floor().max(0.0) as usize).min(bins.len() - 1);
        let b = (((t0 + ms_per_px) * bins_per_ms).ceil() as usize).clamp(a + 1, bins.len());
        let band = mipmap.column_range(bins, a, b, half);
        let colour = band.map_or(fallback, |c| c.colour);
        let x = time_left + sub_px + column as f32 + 0.5;
        let top = (mid - (px.max * gain).clamp(-1.0, 1.0) * half).clamp(song_row.top(), song_row.bottom());
        let bottom = (mid - (px.min * gain).clamp(-1.0, 1.0) * half).clamp(song_row.top(), song_row.bottom());
        if band.is_some_and(|c| c.clipped) {
            push_quad(&mut caps, Rect::from_min_size(Pos2::new(x - 0.5, top), egui::vec2(1.0, 2.0)), clip_red);
            push_quad(&mut caps, Rect::from_min_size(Pos2::new(x - 0.5, (bottom - 2.0).max(song_row.top())), egui::vec2(1.0, 2.0)), clip_red);
        }
        xs.push(x);
        shown.push(px);
        colors.push(if detail { colour } else { Color32::from_rgb(83, 159, 165).lerp_to_gamma(colour, 0.12) });
    }
    let painter = painter.with_clip_rect(song_row);
    let edge = crate::theme::palette().text.gamma_multiply(0.55);
    crate::browser::wave_paint::paint_pixels(&painter, mid, half, &xs, &shown, gain, |i| colors[i], edge);
    let mut markers = painter.clone();
    if !detail {
        markers.multiply_opacity(0.25);
    }
    paint_song_transients(&markers, song_row, time_left, width, start_ms, ms_per_px, duration_ms, offset_ms, mipmap, gain);
    if !caps.vertices.is_empty() {
        painter.add(Shape::mesh(caps));
    }
}

/// Paints world-time-locked precomputed drum transient lines (`mipmap.transients`) across `song_row`.
/// Because transients are pinned to fixed song-time `WaveBin` indices, lines glide smoothly at
/// sub-pixel screen positions during scrolling and never blink, jump, or swap colors.
#[allow(clippy::too_many_arguments)]
fn paint_song_transients(
    painter: &Painter,
    song_row: Rect,
    time_left: f32,
    width: f32,
    start_ms: f64,
    ms_per_px: f64,
    duration_ms: f64,
    offset_ms: f64,
    mipmap: &WaveMipmap,
    gain: f32,
) {
    let (ms_per_bin, transients) = mipmap.guide_lines(duration_ms);
    if transients.is_empty() || duration_ms <= 0.0 || ms_per_px <= 0.0 || width <= 0.0 {
        return;
    }
    let min_y = song_row.top() + 1.0;
    let max_y = song_row.bottom() - 1.0;
    if max_y - min_y < 1.0 {
        return;
    }
    let mid = song_row.center().y;
    let full_half = (max_y - min_y) * 0.5;
    let line_half = full_half * dawsu_application::wave_gain::clamp(gain).min(1.0);
    let top = (mid - line_half).clamp(min_y, max_y);
    let bottom = (mid + line_half).clamp(top, max_y);
    if bottom - top < 1.0 {
        return;
    }
    // Start 48 px left of the viewport so the 5 px declutter spacing settles before `time_left`.
    let scan_start_ms = (start_ms - offset_ms) - 48.0 * ms_per_px;
    let scan_end_ms = (start_ms - offset_ms) + (f64::from(width) + 4.0) * ms_per_px;
    let at = |t: &crate::wave::SongTransient| (t.bin as f64 + 0.5) * ms_per_bin + t.correction_ms;
    let start_idx = transients.partition_point(|t| at(t) < scan_start_ms);
    let end_idx = transients.partition_point(|t| at(t) <= scan_end_ms);
    if start_idx >= end_idx {
        return;
    }

    let visible = &transients[start_idx..end_idx];
    let mut mesh = Mesh::default();
    mesh.vertices.reserve(visible.len().saturating_mul(12));
    mesh.indices.reserve(visible.len().saturating_mul(18));
    let shadow = Color32::from_black_alpha(150);
    let min_gap_px = crate::wave::TRANSIENT_COOLDOWN_COLS as f32;
    let mut last_x = [f32::NEG_INFINITY; 3];
    let right_limit = time_left + width + 3.0;
    let guides = Guides::read(painter.ctx());
    for group in visible.chunk_by(|a, b| a.bin == b.bin) {
        for t in group {
            if !guides.accepts(t) {
                continue;
            }
            let t_ms = at(t);
            let x = time_left + ((t_ms + offset_ms - start_ms) / ms_per_px) as f32;
            if x - last_x[t.drum] < min_gap_px {
                continue;
            }
            last_x[t.drum] = x;
            if x < time_left - 3.0 || x > right_limit {
                continue;
            }
            let (top, bottom) = guides.span(group, t.drum, top, bottom);
            let half = guides.width * 0.5;
            push_quad(&mut mesh, Rect::from_min_max(Pos2::new(x - half - 1., top), Pos2::new(x + half + 1., bottom)), shadow);
            push_quad(&mut mesh, Rect::from_min_max(Pos2::new(x - half, top), Pos2::new(x + half, bottom)), guides.color(t.drum));
        }
    }
    if !mesh.vertices.is_empty() {
        painter.with_clip_rect(song_row).add(Shape::mesh(mesh));
    }
}

/// Ctrl+Alt+wheel over the Song row: the new vertical waveform zoom (one notch is one step, up
/// taller), or none. The wheel events it reads are taken out of this frame's input, so the
/// timeline's own Ctrl and Alt wheel gestures (time zoom, snap step) do not also run.
pub fn take_wave_gain_wheel(ui: &egui::Ui, song_row: Rect, gain: f32) -> Option<f32> {
    if !ui.rect_contains_pointer(song_row) {
        return None;
    }
    let is_gain_wheel = |e: &egui::Event| matches!(e, egui::Event::MouseWheel { modifiers, delta, .. } if (modifiers.ctrl || modifiers.command) && modifiers.alt && delta.y != 0.0);
    let (count, notches) = ui.input(|i| {
        i.events.iter().filter(|e| is_gain_wheel(e)).fold((0, 0i32), |(n, sum), e| match e {
            egui::Event::MouseWheel { delta, .. } if delta.y > 0.0 => (n + 1, sum + 1),
            _ => (n + 1, sum - 1),
        })
    });
    if count == 0 {
        return None;
    }
    ui.ctx().input_mut(|i| i.events.retain(|e| !is_gain_wheel(e)));
    Some(dawsu_application::wave_gain::stepped(gain, notches))
}

/// Where the legend and `wave_gain_control` overlay sit at the top-right of the Song row,
/// or none in a row too small. Never reserves vertical space above the waveform.
fn wave_gain_strip(song_row: Rect) -> Option<Rect> {
    let (w, h) = (236.0, 18.0);
    let padding = (song_row.height() - crate::timeline_ux::SONG_H_MIN).clamp(2.0, 4.0);
    (song_row.height() >= 2.0 * h && song_row.width() >= w + 12.0)
        .then(|| Rect::from_min_size(Pos2::new(song_row.right() - w - 6.0, song_row.top() + padding), egui::vec2(w, h)))
}

/// Width of the strip's right end with the `-`, value and `+` buttons.
const GAIN_BUTTONS_W: f32 = 76.0;

/// The strip's right end with the zoom buttons.
fn wave_gain_buttons(song_row: Rect) -> Option<Rect> {
    wave_gain_strip(song_row).map(|strip| Rect::from_min_max(Pos2::new(strip.right() - GAIN_BUTTONS_W, strip.top()), strip.max))
}

/// Each drum's name, band, color and the rect of its name in the legend.
fn legend_items(strip: Rect) -> [(&'static str, &'static str, Color32, Rect); 3] {
    let mut x = strip.left() + 6.0;
    crate::wave::drum_legend().map(|(name, band, colour)| {
        let text = Rect::from_min_size(Pos2::new(x + 11.0, strip.top()), egui::vec2(34.0, strip.height()));
        x = text.right() + 4.0;
        (name, band, colour, text)
    })
}

#[cfg(test)]
fn transient_solo(ctx: &egui::Context) -> Option<usize> {
    let guides = Guides::read(ctx);
    let mut bands = (0..3).filter(|&b| guides.visible(b));
    let first = bands.next()?;
    bands.next().is_none().then_some(first)
}

/// The drum color legend (Kick, Snare, Hats) as a crisp translucent overlay pill at the top-right
/// of the Song row, painted ON TOP OF the full-height waveform.
pub(crate) fn paint_drum_legend(painter: &Painter, song_row: Rect) {
    let Some(strip) = wave_gain_strip(song_row) else { return };
    let p = crate::theme::palette();
    painter.rect(
        strip,
        crate::theme::RADIUS_PANEL,
        Color32::from_rgba_unmultiplied(p.canvas.r(), p.canvas.g(), p.canvas.b(), 204),
        Stroke::new(1.0, p.border.gamma_multiply(0.75)),
        egui::StrokeKind::Inside,
    );
    let guides = Guides::read(painter.ctx());
    for (drum, (name, _, _, text)) in legend_items(strip).into_iter().enumerate() {
        let dim = !guides.visible(drum);
        let colour = guides.color(drum);
        let colour = if dim { colour.gamma_multiply(0.35) } else { colour };
        let key = Rect::from_center_size(Pos2::new(text.left() - 7.0, strip.center().y), egui::vec2(8.0, 8.0));
        painter.rect_filled(key, crate::theme::RADIUS_MARK, colour);
        painter.text(text.left_center(), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(11.0), if dim { p.secondary } else { p.text });
    }
}

/// Whether the pointer is on the Song row's legend or zoom buttons, so the row's own press (scrub the
/// playhead, click an object) leaves it to them.
pub fn over_wave_gain_control(ui: &egui::Ui, song_row: Rect) -> bool {
    wave_gain_strip(song_row).is_some_and(|at| ui.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos())).is_some_and(|p| at.contains(p)))
}

/// The vertical zoom control at the Song row's top right: `-`, the zoom (click: back to 1x) and
/// `+`; `-` is off at 0.25x and `+` at 8x. The legend names beside it (painted by
/// `paint_drum_legend`) toggle a single band of markers. Returns the new zoom when a
/// button asks for one.
pub fn wave_gain_control(ui: &mut egui::Ui, song_row: Rect, gain: f32) -> Option<f32> {
    use dawsu_application::wave_gain::{MAX, MIN, label, stepped};
    let p = crate::theme::palette();
    let (strip, buttons) = (wave_gain_strip(song_row)?, wave_gain_buttons(song_row)?);
    for (drum, (name, band, _, text)) in legend_items(strip).into_iter().enumerate() {
        let id = ui.scope_id().with(("song-wave-legend", name));
        let legend = ui.interact(text.with_min_x(text.left() - 11.), id, egui::Sense::click());
        legend.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        Guides::read(ui.ctx()).controls(legend, drum, name, band);
    }
    ui.painter().rect_filled(buttons, crate::theme::RADIUS_PANEL, p.canvas.gamma_multiply(0.85));
    let h = strip.height();
    let mut next = None;
    let button = |ui: &mut egui::Ui, at: Rect, text: &str, enabled: bool, tip: &str| {
        crate::controls::enabled_ui(ui, enabled, |ui| ui.put(at, egui::Button::new(egui::RichText::new(text).size(11.0)).small().frame(false)))
            .inner
            .on_hover_text(tip)
            .on_disabled_hover_text(tip)
            .clicked()
    };
    let tip = "Waveform height (Ctrl+Alt+wheel over the song)";
    let minus = Rect::from_min_size(Pos2::new(strip.right() - 72.0, strip.top()), egui::vec2(16.0, h));
    let value = Rect::from_min_size(Pos2::new(strip.right() - 56.0, strip.top()), egui::vec2(38.0, h));
    let plus = Rect::from_min_size(Pos2::new(strip.right() - 18.0, strip.top()), egui::vec2(16.0, h));
    if button(ui, minus, "−", gain > MIN, tip) {
        next = Some(stepped(gain, -1));
    }
    if button(ui, value, &label(gain), true, "Waveform height: click for 1x") {
        next = Some(1.0);
    }
    if button(ui, plus, "+", gain < MAX, tip) {
        next = Some(stepped(gain, 1));
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wave::{WaveMipmap, column};
    use egui_kittest::kittest::{NodeT, Queryable};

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
    fn diamond_radius_and_pointer_reach_follow_lane_height() {
        for (height, radius) in [(16., 6.), (20., 8.), (21., 8.), (22., 9.), (23., 9.), (24., 10.), (40., 10.), (65., 10.)] {
            assert_eq!(hit_diamond_radius(height), radius);
            for zoom in [0.1, 1., 5., 50.] {
                assert_eq!(hit_reach_ms(height, zoom), f64::from(radius + 2.) * zoom);
            }
        }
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

    fn loud_bins() -> Vec<WaveBin> {
        (0..400)
            .map(|i| {
                let (low, mid, high) = match (i / 100) % 3 {
                    0 => (1.0, 0.2, 0.05),
                    1 => (0.25, 0.9, 0.3),
                    _ => (0.05, 0.2, 0.85),
                };
                let amp = if i % 100 < 50 { 0.9 } else { 0.05 };
                WaveBin { peak: amp, true_peak: amp, amp_l: amp, amp_r: amp, low, mid, high }
            })
            .collect()
    }

    /// Rows of the rendered image whose pixels differ from the black background.
    fn painted_rows(gain: f32) -> usize {
        let _guard = crate::smoke_tests::warp_snapshot_guard();
        let bins = loud_bins();
        let mip = WaveMipmap::build(&bins);
        let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(400.0, 120.0)).build_ui(move |ui| {
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("wave-test")));
            let row = Rect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(400.0, 120.0));
            painter.rect_filled(row, 0.0, Color32::BLACK);
            paint_waveform_lod_gain(&painter, row, 0.0, 400.0, 0.0, 1.0, 400.0, 0.0, &bins, &mip, Color32::RED, gain);
        });
        harness.run();
        let img = harness.render().expect("wgpu render");
        (0..img.height()).filter(|&y| (0..img.width()).any(|x| img.get_pixel(x, y).0[..3] != [0, 0, 0])).count()
    }

    /// The real wgpu render: the waveform at 1x fills most of the row; at 0.25x it is about a
    /// quarter as tall; at 8x it fills the row and stops at its edge.
    #[test]
    #[cfg_attr(target_os = "linux", ignore = "the Linux CI runner has no wgpu adapter; runs on Windows (WARP) and macOS")]
    fn render_song_waveform_vertical_zoom_scales_the_height() {
        let full = painted_rows(1.0);
        let quarter = painted_rows(0.25);
        let eight = painted_rows(8.0);
        assert!(full >= 100, "1x covers the row: {full}");
        assert!(quarter < full / 2 && quarter > 15, "0.25x is much flatter: {quarter} vs {full}");
        assert!(eight <= 120 && eight >= full, "8x is cut at the row edge: {eight}");
    }

    /// The painted rows (top, bottom) of each image column, or none for an empty column.
    fn column_extents(gain: f32) -> Vec<Option<(u32, u32)>> {
        let _guard = crate::smoke_tests::warp_snapshot_guard();
        let (levels, bins) = click_after_silence();
        let mip = WaveMipmap::build(&bins);
        let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(400.0, 120.0)).build_ui(move |ui| {
            let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("song-wave-test")));
            let row = Rect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(400.0, 120.0));
            painter.rect_filled(row, 0.0, Color32::BLACK);
            paint_song_wave(&painter, row, 0.0, 400.0, 0.0, 1.0, 400.0, 0.0, &bins, &mip, Some(&levels), Color32::RED, gain);
        });
        harness.run();
        let img = harness.render().expect("wgpu render");
        (0..img.width())
            .map(|x| {
                let lit: Vec<u32> = (0..img.height()).filter(|&y| img.get_pixel(x, y).0[..3] != [0, 0, 0]).collect();
                Some((*lit.first()?, *lit.last()?))
            })
            .collect()
    }

    /// 400 ms at 8 kHz: silence, then a loud 1 kHz tone from 200 ms.
    fn click_after_silence() -> (dawsu_application::WaveLevels, Vec<WaveBin>) {
        let samples: Vec<f32> = (0..3_200).map(|i| if i < 1_600 { 0.0 } else { 0.8 * (i as f32 * std::f32::consts::TAU * 1_000.0 / 8_000.0).sin() }).collect();
        // The transient overlay needs the same attack time as the rendered levels.
        let (milliseconds, _) = samples.as_chunks::<8>();
        let bins = milliseconds
            .iter()
            .map(|ms| {
                let peak = ms.iter().map(|s| s.abs()).fold(0.0, f32::max);
                WaveBin { peak, true_peak: peak, amp_l: peak, amp_r: peak, mid: peak, ..Default::default() }
            })
            .collect();
        (dawsu_application::WaveLevels::from_samples(&samples, 1, 8_000), bins)
    }

    /// The real wgpu render of the Cubase-style song waveform: a flat line through the silence,
    /// the attack where it really starts, and the vertical zoom scales it.
    #[test]
    #[cfg_attr(target_os = "linux", ignore = "the Linux CI runner has no wgpu adapter; runs on Windows (WARP) and macOS")]
    fn render_song_wave_is_flat_before_the_attack_and_zooms() {
        let cols = column_extents(1.0);
        for (x, c) in cols.iter().enumerate().take(195) {
            let (top, bottom) = c.unwrap_or_else(|| panic!("column {x} has the flat line"));
            assert!(bottom - top <= 3 && (57..=63).contains(&top), "column {x} is flat: {top}..{bottom}");
        }
        for (x, c) in cols.iter().enumerate().skip(203).take(190) {
            let (top, bottom) = c.unwrap_or_else(|| panic!("column {x} is painted"));
            assert!(bottom - top >= 80, "column {x} shows the loud tone: {top}..{bottom}");
        }
        let quarter = column_extents(0.25);
        let (top, bottom) = quarter[300].expect("painted");
        assert!((20..=35).contains(&(bottom - top)), "0.25x is a quarter as tall: {top}..{bottom}");
    }

    /// One frame folds 1 to 4 stored columns per pixel, so even a 10-minute song zoomed all the
    /// way out costs far less than a frame (criterion 4: nothing over 16 ms on the UI thread).
    #[test]
    fn folding_a_long_song_for_one_frame_is_fast() {
        let samples: Vec<f32> = (0..8_000 * 600).map(|i| ((i % 97) as f32 / 97.0) - 0.5).collect();
        let levels = dawsu_application::WaveLevels::from_samples(&samples, 1, 8_000);
        let started = std::time::Instant::now();
        let px = levels.pixels(0.0, 600_000.0 / 2_000.0, 2_000);
        let took = started.elapsed();
        assert!(px.iter().all(Option::is_some));
        assert!(took < std::time::Duration::from_millis(16), "a frame's fold took {took:?}");
    }

    /// Ctrl+Alt+wheel over the Song row steps the zoom and takes the wheel events, so the
    /// timeline's own Ctrl wheel zoom does not also run; elsewhere it does nothing.
    #[test]
    fn ctrl_alt_wheel_over_the_song_row_steps_the_vertical_zoom() {
        struct State {
            gain: f32,
            left_over: usize,
        }
        let row = Rect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(300.0, 60.0));
        let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(300.0, 100.0)).build_ui_state(
            move |ui, state: &mut State| {
                if let Some(next) = take_wave_gain_wheel(ui, row, state.gain) {
                    state.gain = next;
                }
                state.left_over = ui.input(|i| i.events.iter().filter(|e| matches!(e, egui::Event::MouseWheel { .. })).count());
            },
            State { gain: 1.0, left_over: 0 },
        );
        let wheel = |harness: &mut egui_kittest::Harness<'_, State>, at: Pos2, y: f32| {
            harness.event(egui::Event::PointerMoved(at));
            harness.event(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, y),
                modifiers: egui::Modifiers { ctrl: true, alt: true, command: true, ..Default::default() },
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
            });
            harness.step();
        };
        for _ in 0..4 {
            wheel(&mut harness, Pos2::new(100.0, 30.0), -1.0);
        }
        assert!((harness.state().gain - 0.5).abs() < 1e-3, "four notches down halve the height: {}", harness.state().gain);
        assert_eq!(harness.state().left_over, 0, "the wheel is taken");
        for _ in 0..40 {
            wheel(&mut harness, Pos2::new(100.0, 30.0), 1.0);
        }
        assert_eq!(harness.state().gain, dawsu_application::wave_gain::MAX, "clamped at 8x");
        wheel(&mut harness, Pos2::new(100.0, 90.0), -1.0);
        assert_eq!(harness.state().gain, dawsu_application::wave_gain::MAX, "outside the row the wheel is not taken");
        assert_eq!(harness.state().left_over, 1);
    }

    /// The control shows the legend and the zoom; - and + step it, the value resets it to 1x.
    #[test]
    fn the_song_row_control_shows_the_legend_and_steps_the_zoom() {
        let row = Rect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(500.0, 80.0));
        let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(500.0, 80.0)).build_ui_state(
            move |ui, gain: &mut f32| {
                if let Some(next) = wave_gain_control(ui, row, *gain) {
                    *gain = next;
                }
            },
            2.0f32,
        );
        harness.run();
        for name in ["Kick", "Snare", "Hats"] {
            let _ = harness.get_by_label(name);
        }
        harness.get_by_label("+").click();
        harness.run();
        assert!((*harness.state() - 2.0 * dawsu_application::wave_gain::STEP).abs() < 1e-3);
        harness.get_by_label("−").click();
        harness.run();
        assert!((*harness.state() - 2.0).abs() < 1e-3);
        harness.get_by_label("2.0x").click();
        harness.run();
        assert_eq!(*harness.state(), 1.0);
        // - is off at 0.25x and + at 8x.
        for (gain, off, on) in [(dawsu_application::wave_gain::MIN, "−", "+"), (dawsu_application::wave_gain::MAX, "+", "−")] {
            *harness.state_mut() = gain;
            harness.run();
            assert!(harness.get_by_label(off).accesskit_node().is_disabled(), "{off} is off at {gain}x");
            assert!(!harness.get_by_label(on).accesskit_node().is_disabled(), "{on} is on at {gain}x");
            harness.get_by_label(off).click();
            harness.run();
            assert_eq!(*harness.state(), gain, "a click on the off {off} does nothing");
        }
    }

    /// The legend and zoom controls overlay the top-right of `song_row` without reducing the
    /// waveform's vertical height: waveform geometry spans the entire `song_row` including behind
    /// the overlay strip.
    #[test]
    fn legend_and_zoom_overlay_top_right_without_shrinking_song_row() {
        let bins: Vec<WaveBin> = (0..200).map(|_| WaveBin { peak: 0.95, true_peak: 0.95, amp_l: 0.95, amp_r: 0.95, low: 1.0, mid: 0.1, high: 0.05 }).collect();
        let mip = WaveMipmap::build(&bins);
        for height in [44.0_f32, 84.0, 140.0, 220.0] {
            let row = Rect::from_min_size(Pos2::new(100.0, 75.0), egui::vec2(500.0, height));
            let strip = wave_gain_strip(row).expect("overlay strip fits");
            assert!(row.contains_rect(strip), "overlay strip sits inside song_row at height {height}");
            assert!(strip.top() < row.top() + 8.0 && strip.right() <= row.right(), "overlay sits at top-right");

            let ctx = egui::Context::default();
            let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 400.0))), ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                let painter = ui.painter();
                paint_waveform_lod_gain(painter, row, row.left(), row.width(), 0.0, 1.0, 200.0, 0.0, &bins, &mip, Color32::RED, 1.0);
            });
            out.textures_delta.clear();
            let (mut min_y, mut max_y) = (f32::INFINITY, f32::NEG_INFINITY);
            for clipped in &out.shapes {
                if let Shape::Mesh(mesh) = &clipped.shape {
                    for v in &mesh.vertices {
                        min_y = min_y.min(v.pos.y);
                        max_y = max_y.max(v.pos.y);
                    }
                }
            }
            assert!(min_y < strip.bottom(), "waveform reaches behind the top overlay strip (min_y={min_y}, strip_bottom={})", strip.bottom());
            assert!(min_y >= row.top() - 0.5 && max_y <= row.bottom() + 0.5, "waveform stays inside full song_row");
            assert!((max_y - min_y) >= height * 0.9, "waveform spans full song_row height ({min_y}..{max_y} in {height})");
        }
    }

    #[test]
    fn drum_attack_uses_the_fine_waveform_instead_of_the_coarse_bin_centre() {
        let mut samples = vec![0.; 4800];
        samples[45 * 48..60 * 48].fill(0.9);
        let levels = dawsu_application::WaveLevels::from_samples(&samples, 1, 48000);
        let mut bins = vec![dawsu_application::WaveBin::default(); 10];
        bins[4].amp_l = 1.;
        bins[4].low = 1.;
        let mut map = crate::wave::WaveMipmap::build(&bins);
        map.refine_attacks(&levels);
        let t = map.transients[0].bin as f64 * 10. + 5. + map.transients[0].correction_ms;
        assert!((t - 45.).abs() < 0.5);
        samples[45 * 48..48 * 48].fill(0.);
        let levels = dawsu_application::WaveLevels::from_samples(&samples, 1, 48000);
        map.refine_attacks(&levels);
        let t = map.transients[0].bin as f64 * 10. + 5. + map.transients[0].correction_ms;
        assert!((t - 48.).abs() < 0.5, "actual attack 48ms, coarse marker {t}");
    }

    /// Sharp kick attacks (both from silence and inside a loud compressed mix) render crisp
    /// full-height 2 px orange transient lines strictly inside `song_row`, while a steady tone
    /// renders 0 transient lines.
    #[test]
    fn transient_lines_render_one_orange_line_per_kick_and_stay_inside_song_row() {
        let kick = crate::wave::transient_colors()[0];
        let row = Rect::from_min_size(Pos2::new(20.0, 60.0), egui::vec2(200.0, 84.0));
        let inspect_kick_lines = |bins: &[WaveBin]| -> Vec<Rect> {
            let mip = WaveMipmap::build(bins);
            let ctx = egui::Context::default();
            let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 400.0))), ..Default::default() };
            let mut out = ctx.run_ui(raw, |ui| {
                let painter = ui.painter();
                paint_waveform_lod_gain(painter, row, row.left(), row.width(), 0.0, 1.0, bins.len() as f64, 0.0, bins, &mip, Color32::RED, 1.0);
            });
            out.textures_delta.clear();
            let mut rects = Vec::new();
            for clipped in &out.shapes {
                if let Shape::Mesh(mesh) = &clipped.shape {
                    assert!(clipped.clip_rect.top() >= row.top() - 0.01 && clipped.clip_rect.bottom() <= row.bottom() + 0.01);
                    for quad in mesh.vertices.as_chunks::<4>().0 {
                        if quad.iter().all(|v| v.color == kick) {
                            let min_x = quad.iter().map(|v| v.pos.x).fold(f32::INFINITY, f32::min);
                            let max_x = quad.iter().map(|v| v.pos.x).fold(f32::NEG_INFINITY, f32::max);
                            let min_y = quad.iter().map(|v| v.pos.y).fold(f32::INFINITY, f32::min);
                            let max_y = quad.iter().map(|v| v.pos.y).fold(f32::NEG_INFINITY, f32::max);
                            rects.push(Rect::from_min_max(Pos2::new(min_x, min_y), Pos2::new(max_x, max_y)));
                        }
                    }
                }
            }
            rects
        };

        // Single sharp kick attack at column 60 with exponential decay.
        let kick_bins: Vec<WaveBin> = (0..120)
            .map(|i| {
                let amp = if i < 60 { 0.03 } else { 0.92 * 0.85_f32.powi(i - 60) };
                WaveBin { peak: amp, true_peak: amp, amp_l: amp, amp_r: amp, low: 1.0, mid: 0.1, high: 0.05 }
            })
            .collect();
        let lines = inspect_kick_lines(&kick_bins);
        assert_eq!(lines.len(), 1, "one sharp kick attack must draw exactly 1 vivid orange transient line");
        assert!((lines[0].width() - 2.0).abs() < 0.01, "transient line must be 2.0 px wide: {:?}", lines[0]);
        assert!(lines[0].top() >= row.top() && lines[0].bottom() <= row.bottom(), "transient line must stay strictly inside song_row: {:?}", lines[0]);
        assert!(lines[0].height() >= row.height() - 3.0, "transient line at 1x gain must span full song_row height: {:?}", lines[0]);

        // Loud continuous mix with two kick bursts still triggers 2 crisp orange transient lines.
        let mut loud_mix: Vec<WaveBin> =
            (0..120).map(|_| WaveBin { peak: 0.84, true_peak: 0.84, amp_l: 0.84, amp_r: 0.84, low: 0.18, mid: 0.70, high: 0.22 }).collect();
        for at in [30usize, 80usize] {
            loud_mix[at] = WaveBin { peak: 0.93, true_peak: 0.93, amp_l: 0.93, amp_r: 0.93, low: 0.78, mid: 0.68, high: 0.20 };
            loud_mix[at + 1] = WaveBin { peak: 0.88, true_peak: 0.88, amp_l: 0.88, amp_r: 0.88, low: 0.44, mid: 0.69, high: 0.21 };
        }
        let mix_lines = inspect_kick_lines(&loud_mix);
        assert_eq!(mix_lines.len(), 2, "loud mix with 2 kick bursts must draw 2 orange transient lines: {mix_lines:?}");

        // Steady tone produces 0 transient lines.
        let steady_bins = vec![WaveBin { peak: 0.8, true_peak: 0.8, amp_l: 0.8, amp_r: 0.8, low: 1.0, mid: 0.1, high: 0.05 }; 120];
        let steady_lines = inspect_kick_lines(&steady_bins);
        assert_eq!(steady_lines.len(), 0, "steady tone must draw 0 false transient lines");
    }

    #[test]
    fn legend_solos_switch_and_reset() {
        let row = Rect::from_min_size(Pos2::ZERO, egui::vec2(500., 80.));
        let mut harness = egui_kittest::Harness::builder().with_size(row.size()).build_ui_state(
            move |ui, solo: &mut Option<usize>| {
                wave_gain_control(ui, row, 1.);
                *solo = transient_solo(ui.ctx());
            },
            None,
        );
        harness.run();
        for (name, expected) in [("Kick", Some(0)), ("Snare", Some(1)), ("Hats", Some(2)), ("Hats", None)] {
            harness.get_by_label(name).click();
            harness.run();
            assert_eq!(*harness.state(), expected);
        }
        harness.get_by_label("Kick").click();
        harness.run();
        harness.get_by_label("Snare").click_modifiers(egui::Modifiers::CTRL);
        harness.run();
        assert_eq!(*harness.state(), None, "combined bands must not solo Snare");
        harness.get_by_label("Kick").click_modifiers(egui::Modifiers::CTRL);
        harness.run();
        assert_eq!(*harness.state(), Some(1));
    }

    #[test]
    fn legend_and_zoom_buttons_take_the_song_rows_clicks() {
        let row = Rect::from_min_size(Pos2::new(0.0, 0.0), egui::vec2(500.0, 80.0));
        let strip = wave_gain_strip(row).expect("strip");
        let buttons = wave_gain_buttons(row).expect("buttons");
        for (name, _, _, text) in legend_items(strip) {
            assert!(!buttons.intersects(text), "{name} is outside the buttons");
        }
        let probe = |at: Pos2| {
            let ctx = egui::Context::default();
            let mut over = false;
            let input = egui::RawInput { events: vec![egui::Event::PointerMoved(at)], ..Default::default() };
            ctx.run_ui(input, |ui| {
                over = over_wave_gain_control(ui, row);
            })
            .textures_delta
            .clear();
            over
        };
        assert!(probe(buttons.center()), "the buttons take the press");
        assert!(probe(legend_items(strip)[0].3.center()), "the Kick legend must not seek");
    }

    /// A 2 s mono 16-bit WAV of a loud 1 kHz tone at 22.05 kHz.
    fn tone_wav() -> Vec<u8> {
        let (rate, frames) = (22_050u32, 44_100u32);
        let tone = |i: u32| ((i as f32 * std::f32::consts::TAU * 1_000.0 / rate as f32).sin() * 20_000.0) as i16;
        dawsu_test_support::wav16(rate, 1, &(0..frames).map(tone).collect::<Vec<i16>>())
    }

    /// In the whole editor: the song's levels arrive from the worker, the Song row shows the
    /// legend, its + button and Ctrl+Alt+wheel set the waveform height, and neither seeks the
    /// playhead nor zooms the time axis.
    #[test]
    fn kittest_editor_song_row_zoom_control_sets_the_height_only() {
        let _guard = crate::smoke_tests::warp_snapshot_guard();
        let scratch = dawsu_test_support::Scratch::new("song-wave-editor");
        let dir = scratch.path("map");
        std::fs::create_dir_all(&dir).expect("map folder");
        std::fs::write(dir.join("song.wav"), tone_wav()).expect("song");
        let osu = dir.join("map.osu");
        std::fs::write(&osu, "osu file format v14\n\n[General]\nAudioFilename: song.wav\nMode: 0\n\n[Metadata]\nTitle:Wave\nArtist:dawsu!\nCreator:Tests\nVersion:Normal\n\n[TimingPoints]\n0,500,4,1,0,70,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n").expect("osu");
        let mut harness = crate::smoke_tests::build_harness(&scratch);
        crate::smoke_tests::open_copied_map(&mut harness, osu);
        crate::smoke_tests::step_until(&mut harness, std::time::Duration::from_secs(20), |n| n.app.active_wave_levels().is_some());
        harness.run_steps(2);
        for name in ["Kick", "Snare", "Hats"] {
            let _ = harness.get_by_label(name);
        }
        let (position, ms_per_px) = (harness.state().app.position_ms(), harness.state().view.ms_per_px);
        let plus = harness.query_all_by_label("+").min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y)).expect("the Song row + button");
        plus.click();
        harness.run_steps(2);
        assert!((harness.state().app.wave_gain() - dawsu_application::wave_gain::STEP).abs() < 1e-3, "+ makes the waveform taller");
        assert_eq!(harness.state().app.position_ms(), position, "the + click does not seek");
        let row = harness.get_by_label("Kick").rect();
        harness.event(egui::Event::PointerMoved(Pos2::new(row.min.x - 200.0, row.center().y + 10.0)));
        harness.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, -1.0),
            modifiers: egui::Modifiers { ctrl: true, alt: true, command: true, ..Default::default() },
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
        });
        harness.run_steps(2);
        assert_eq!(harness.state().app.wave_gain(), 1.0, "one notch down goes back to 1x");
        assert_eq!(harness.state().app.position_ms(), position, "the control does not seek");
        assert_eq!(harness.state().view.ms_per_px, ms_per_px, "Ctrl+Alt+wheel does not zoom the time axis");
    }
}
