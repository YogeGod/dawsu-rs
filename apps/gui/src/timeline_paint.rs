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
#[path = "../../../tests/apps/gui/unit/timeline_paint.rs"]
mod tests;
