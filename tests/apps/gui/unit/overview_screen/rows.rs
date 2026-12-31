use super::super::marks::tests::{INSIDE, hit, mapping};
use super::*;
use dawsu_application::mapset_overview::RowSource;
use dawsu_hitsounding::volume_envelope::{CurveKind, VolumePoint};

const GUIDE: Color32 = Color32::from_rgba_unmultiplied_const(0xf5, 0xf5, 0xf7, GUIDE_ALPHA);

#[test]
fn expert_plus_region_shows_on_the_canvas() {
    let p = crate::theme::DARK;
    let canvas = p.canvas;
    let (fill, rim) = region_colors(Tier::ExpertPlus, &p);
    let rim_contrast = contrast(rim, canvas);
    assert!(rim_contrast >= 3.0, "rim contrast {rim_contrast:.2}:1");
    assert!(luminance(fill) > luminance(canvas), "the fill is lighter than the canvas");
    assert_eq!(region_colors(Tier::Hard, &p).1, tier_colors(Tier::Hard).0);
}

const TIERS: [Tier; 7] = [Tier::Easy, Tier::Normal, Tier::Hard, Tier::Insane, Tier::Expert, Tier::ExpertPlus, Tier::Unrated];

/// Every built-in color scheme (`schemes.rs` presets), by id.
fn presets() -> Vec<(&'static str, Palette)> {
    crate::schemes::SCHEMES
        .iter()
        .map(|(id, _, _)| (*id, crate::schemes::native_palette(&crate::schemes::ColorConfig { scheme: (*id).into(), rows: Default::default() })))
        .collect()
}

/// Every volume mark color keeps 3:1 on every region fill it can sit on (WCAG 1.4.11), on every
/// built-in scheme; on the default scheme the fills stay the calmer tier blend of
/// the owner-approved mockup.
#[test]
fn volume_marks_keep_3_to_1_on_every_region_fill() {
    for (id, p) in presets() {
        let fills: Vec<(String, Color32)> =
            TIERS.iter().map(|&t| (format!("{t:?}"), region_colors(t, &p).0)).chain([("Master".to_string(), master_region_colors(&p).0)]).collect();
        for (name, fill) in &fills {
            let worst = mark_colors().iter().map(|&mark| contrast(mark, *fill)).fold(f64::INFINITY, f64::min);
            assert!(worst >= MARK_CONTRAST, "{id} {name}: a volume mark reads at {worst:.2}:1 on the region fill");
        }
    }
    let p = crate::theme::DARK;
    for tier in TIERS.into_iter().filter(|t| *t != Tier::ExpertPlus) {
        assert_eq!(region_colors(tier, &p).0, p.canvas.lerp_to_gamma(tier_colors(tier).0, REGION_ALPHA), "{tier:?}: the default look keeps the plain blend");
    }
}

/// Hollow and ringed marks read on every region fill of every built-in scheme too, and keep
/// the scheme's own red and yellow on the default one.
#[test]
fn missing_and_different_marks_keep_3_to_1_on_every_region_fill() {
    for (id, p) in presets() {
        for fill in TIERS.iter().map(|&t| region_colors(t, &p).0).chain([master_region_colors(&p).0]) {
            for color in [p.error, p.warning] {
                let mark = mark_on(color, fill, &p);
                assert!(contrast(mark, fill) >= MARK_CONTRAST, "{id}: {mark:?} on {fill:?}");
            }
        }
    }
    let p = crate::theme::DARK;
    let fill = region_colors(Tier::Insane, &p).0;
    assert_eq!((mark_on(p.error, fill, &p), mark_on(p.warning, fill, &p)), (p.error, p.warning));
}

/// CIE76 color difference of two opaque sRGB colors (CIELAB, D65); about 2.3 is just noticeable.
fn delta_e(a: Color32, b: Color32) -> f64 {
    fn lab(c: Color32) -> [f64; 3] {
        let lin = |v: u8| {
            let s = f64::from(v) / 255.0;
            if s <= 0.040_45 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        };
        let (r, g, b) = (lin(c.r()), lin(c.g()), lin(c.b()));
        let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.950_47;
        let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.088_83;
        let f = |t: f64| if t > 216.0 / 24_389.0 { t.cbrt() } else { (24_389.0 / 27.0 * t + 16.0) / 116.0 };
        [116.0 * f(y) - 16.0, 500.0 * (f(x) - f(y)), 200.0 * (f(y) - f(z))]
    }
    let (a, b) = (lab(a), lab(b));
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The Master region is not the Hard tier's gold: a deeper, darker fill clearly apart in color
/// (CIE76 dE >= 10, at least 1.25:1 darker) and a wider rim, on every built-in scheme.
#[test]
fn master_region_is_apart_from_the_hard_tier() {
    let mut alike = Vec::new();
    for (id, p) in presets() {
        let (master, _) = master_region_colors(&p);
        let (hard, _) = region_colors(Tier::Hard, &p);
        let apart = delta_e(master, hard);
        if apart < 10.0 || luminance(master) >= luminance(hard) || contrast(master, hard) < 1.25 {
            alike.push(format!("{id}: dE {apart:.1}, {:.2}:1", contrast(master, hard)));
        }
    }
    assert!(alike.is_empty(), "Master fill reads like the Hard fill (CIE76 dE < 10, or not darker by 1.25:1): {alike:?}");
    // The Master rim is wider than a tier region's 1 px rim.
    const { assert!(MASTER_RIM_W > 1.0) };
}

/// The guide lines and the Expert+ fill come from the palette and show on every built-in scheme.
#[test]
fn guide_and_expert_plus_fill_show_on_every_scheme() {
    let dark = crate::theme::DARK;
    let ep = region_colors(Tier::ExpertPlus, &dark).0;
    let near = |a: u8, b: u8| a.abs_diff(b) <= 1;
    assert!(near(ep.r(), 0x1d) && near(ep.g(), 0x18) && near(ep.b(), 0x2b), "Obsidian keeps the approved Expert+ fill, got {ep:?}");
    for (id, p) in presets() {
        let (fill, _) = region_colors(Tier::ExpertPlus, &p);
        assert!(luminance(fill) > luminance(p.canvas), "{id}: the Expert+ fill is lighter than the canvas");
        let guide = guide_color(&p);
        assert_eq!(guide.a(), GUIDE_ALPHA);
        let fills = TIERS.iter().map(|&t| region_colors(t, &p).0).chain([master_region_colors(&p).0]);
        for fill in fills {
            let over = fill.lerp_to_gamma(Color32::from_rgb(p.text.r(), p.text.g(), p.text.b()), f32::from(GUIDE_ALPHA) / 255.0);
            assert!(contrast(over, fill) >= 1.1, "{id}: the guide line vanishes on {fill:?}");
        }
    }
}

fn summary(revision: u64) -> DiffSummary {
    DiffSummary {
        path: PathBuf::from("Hard.osu"),
        version: "Hard".into(),
        creator: "m".into(),
        mode: 0,
        status: RowStatus::Ready,
        is_hs: false,
        hits: vec![hit(1000.0, 70, 1)],
        sounds: Default::default(),
        stamp: None,
        revision,
        source: RowSource::Disk,
        stale: false,
    }
}

/// The per-row cache is built again only when the row's revision changes, never per frame.
#[test]
fn marks_rebuild_only_on_a_new_revision() {
    let mut state = State::default();
    let first = state.marks(&summary(1), None).clone();
    assert_eq!(state.built.len(), 1);
    for _ in 0..5 {
        assert_eq!(state.marks(&summary(1), None), &first);
    }
    assert_eq!(state.built.len(), 1, "same revision: no rebuild");
    state.marks(&summary(2), None);
    assert_eq!(state.built.len(), 2, "a new revision rebuilds the row");
    let report = IntegrityReport::default();
    state.marks(&summary(2), Some((&report, 7)));
    state.marks(&summary(2), Some((&report, 7)));
    assert_eq!(state.built.len(), 3, "a new comparison rebuilds it once");
}

fn look(pixels_per_point: f32, guide: Color32) -> Look {
    Look { pixels_per_point, radius: 2.5, guide, missing: Color32::RED, different: Color32::GOLD, dot: Color32::GRAY, snap: true }
}

#[test]
fn unchanged_overview_rows_reuse_meshes_across_playhead_frames() {
    let mut state = State::default();
    let m = mapping(1., 240_000.);
    let rows: Vec<_> = (0..6)
        .map(|r| {
            let mut row = summary(1);
            row.path = format!("Row{r}.osu").into();
            row.hits = (0..2000).map(|i| hit(f64::from(i * 117 + r), (i % 100) as u8, 1 << ((i * 7 + r) % 12))).collect();
            row
        })
        .collect();
    let meshes = |state: &mut State| rows.iter().map(|row| state.mesh(row, None, INSIDE, &m, &look(1., GUIDE), None)).collect::<Vec<_>>();
    let first = meshes(&mut state);
    let mut rebuilt = 0;
    for _ in 0..60 {
        for ((mesh, drawn), (original, count)) in meshes(&mut state).iter().zip(&first) {
            assert_eq!(drawn, count);
            rebuilt += usize::from(!Arc::ptr_eq(mesh, original));
        }
    }
    assert_eq!(rebuilt, 0);
}

#[test]
fn overview_mesh_tracks_view_edits_and_physical_pixels() {
    let mut state = State::default();
    let mut row = summary(1);
    let m = mapping(1., 10_000.);
    let tall = INSIDE.expand2(egui::vec2(0., 12.));
    let other = Color32::WHITE;
    let curve = VolumeEnvelope::new(vec![VolumePoint { time_ms: 1000, volume: 20, curve: CurveKind::Linear }]);
    let mut check = |row: &DiffSummary, rect: Rect, view: &Mapping, look: Look, curve: Option<&VolumeEnvelope>| {
        let (cached, count) = state.mesh(row, None, rect, view, &look, curve);
        let (fresh, drawn) = row_mesh(&row_marks(&row.hits, &row.sounds, None), rect, view, &look, curve);
        assert_eq!(count, drawn);
        assert_eq!(*cached, fresh);
    };
    check(&row, INSIDE, &m, look(1., GUIDE), None);
    check(&row, tall, &m, look(1., GUIDE), None);
    check(&row, tall, &m, look(1.5, GUIDE), None);
    check(&row, tall, &m, look(1.5, other), None);
    check(&row, tall, &mapping(2., 10_000.), look(1.5, other), None);
    check(&row, tall, &mapping(2., 10_000.), look(1.5, other), Some(&curve));
    check(&row, INSIDE, &m, look(1., GUIDE), None);
    row.hits[0].1 = 90;
    row.revision += 1;
    check(&row, INSIDE, &m, look(1., GUIDE), None);
    row.hits.push(hit(1500., 45, 1));
    check(&row, INSIDE, &m, look(1., GUIDE), None);
    assert_eq!(state.meshes.len(), 1);
    assert_eq!(state.mesh_bytes, state.meshes[&row.path].mesh.bytes_used());
    state.prune(&MapsetOverview::default());
    assert_eq!(state.mesh_bytes, 0);
    assert!(state.meshes.is_empty());
}
