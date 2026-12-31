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
