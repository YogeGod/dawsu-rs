use super::*;

fn bin(amp: f32, low: f32, mid: f32, high: f32) -> WaveBin {
    WaveBin { peak: amp, low, mid, high, amp_l: amp, amp_r: amp, true_peak: amp }
}

/// A pure mid column takes the snare blue; its peak and RMS follow `waveform`'s scale.
#[test]
fn a_column_takes_its_bands_colour_and_scale() {
    let c = column(&[bin(0.5, 0.0, 1.0, 0.0), bin(0.5, 0.0, 1.0, 0.0)], 40.0).expect("bins");
    assert_eq!((c.peak_l, c.peak_r), (20.5, 20.5));
    assert!(!c.clipped);
    assert!(column(&[bin(1.0, 0.5, 0.5, 0.0)], 40.0).unwrap().clipped);
    assert!((c.rms_l - 14.4).abs() < 1e-4);
    let snare = drum_colors()[1];
    assert_eq!(c.colour, Color32::from_rgba_unmultiplied(snare.r(), snare.g(), snare.b(), 242));
    assert_eq!(column(&[], 40.0), None);
    // Silence takes the quiet blue.
    assert_eq!(wave_colour(0.0, 0.0, 0.0), Color32::from_rgba_unmultiplied(110, 160, 195, 71));
}

/// Synthetic kick, snare and hat columns (one band strong, the others weak, as `analyse` gives
/// for a 60 Hz thump, a 200 Hz-2 kHz crack and 8 kHz noise) each take their own drum color.
#[test]
fn kick_snare_and_hat_columns_take_distinct_drum_colors() {
    let kick = column(&[bin(0.8, 1.0, 0.2, 0.05)], 40.0).unwrap().colour;
    let snare = column(&[bin(0.7, 0.25, 0.9, 0.3)], 40.0).unwrap().colour;
    let hat = column(&[bin(0.4, 0.05, 0.2, 0.85)], 40.0).unwrap().colour;
    // The hue without its opacity (Color32 keeps premultiplied channels).
    let near = |c: Color32, d: Color32| {
        let [r, g, b, _] = c.to_srgba_unmultiplied();
        (i32::from(r) - i32::from(d.r())).abs() + (i32::from(g) - i32::from(d.g())).abs() + (i32::from(b) - i32::from(d.b())).abs() < 40
    };
    let [k, s, h] = drum_colors();
    assert!(near(kick, k), "kick {kick:?}");
    assert!(near(snare, s), "snare {snare:?}");
    assert!(near(hat, h), "hat {hat:?}");
    // The Song row uses the sample browser's drum colors.
    use dawsu_application::media_facets::Role;
    let role = crate::browser::wave_paint::role_color;
    assert_eq!([k, s, h], [role(Role::Kick), role(Role::Snare), role(Role::Hat)]);
    // The three legend colors are far apart in hue (at least 60 degrees).
    let hue = |c: Color32| {
        let [r, g, b] = [c.r(), c.g(), c.b()].map(|v| f32::from(v) / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let d = max - min;
        let h = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        h * 60.0
    };
    let legend = drum_legend();
    for (i, a) in legend.iter().enumerate() {
        for b in &legend[i + 1..] {
            let gap = (hue(a.2) - hue(b.2)).abs();
            let gap = gap.min(360.0 - gap);
            assert!(gap >= 60.0, "{} vs {}: {gap:.0} degrees", a.0, b.0);
        }
    }
}

/// Each drum color, at the opacity of a half-strong column, reads at 3:1 or more on the canvas
/// of every built-in color scheme.
#[test]
fn drum_colors_read_on_every_color_scheme() {
    for (scheme, name, _) in crate::schemes::SCHEMES {
        let canvas = crate::schemes::parse_css_color(&crate::schemes::base_palette(scheme)["canvas"]).expect("canvas color");
        for (drum, _, colour) in drum_legend() {
            let over = |c: u8, bg: u8| (0.75 * f32::from(c) + 0.25 * f32::from(bg)).round() as u8;
            let shown = Color32::from_rgb(over(colour.r(), canvas.r()), over(colour.g(), canvas.g()), over(colour.b(), canvas.b()));
            let ratio = crate::schemes::contrast32(shown, canvas);
            assert!(ratio >= 3.0, "{drum} on {name}: {ratio:.2}");
        }
    }
}

#[test]
fn drum_marker_tracks_the_attack_instead_of_the_later_peak() {
    let mut bins = vec![bin(0., 0., 0., 0.); 20];
    for (i, amp) in [0.45, 0.65, 0.9, 1.].into_iter().enumerate() {
        bins[8 + i] = bin(amp, 1., 0., 0.);
    }
    assert_eq!(detect_bin_transients(&bins)[0].bin, 8);
}

#[test]
fn a_single_sharp_kick_attack_produces_one_orange_transient_line() {
    let kick = |amp: f32| bin(amp, 1.0, 0.15, 0.05);
    // Sharp 1-bin kick attack with exponential decay.
    let mut sharp: Vec<WaveBin> = (0..40).map(|i| kick(if i < 15 { 0.03 } else { 0.92 * 0.82_f32.powi(i - 15) })).collect();
    let lines = detect_bin_transients(&sharp);
    assert_eq!(lines.len(), 1, "one sharp kick attack must yield exactly 1 transient line: {lines:?}");
    assert_eq!(lines[0].bin, 15);
    assert_eq!(lines[0].drum, 0, "kick is dominant low band");
    assert_eq!(lines[0].color, transient_colors()[0], "kick transient line uses vivid orange Kick color");
    assert_eq!(lines[0].color.a(), 255, "transient line must be full alpha");

    // 2-bin ramped attack still yields exactly 1 line, at the attack and not at the later peak.
    sharp[15] = kick(0.48);
    sharp[16] = kick(0.95);
    sharp[17] = kick(0.72);
    let ramped = detect_bin_transients(&sharp);
    assert_eq!(ramped.len(), 1, "ramped kick attack must not smear into multiple lines: {ramped:?}");
    assert_eq!(ramped[0].bin, 15);
    assert_eq!(ramped[0].color, transient_colors()[0]);
}

#[test]
fn a_steady_tone_produces_no_transient_lines() {
    let steady = vec![bin(0.8, 0.2, 0.85, 0.1); 120];
    assert!(detect_bin_transients(&steady).is_empty(), "a steady tone must produce 0 false transient lines");
}

#[test]
fn loud_compressed_mix_detects_kick_snare_and_hat_bursts_without_false_positives() {
    // Brickwalled continuous guitars/mix (~0.84 amp throughout) with discrete drum bursts.
    let mut bins = vec![bin(0.84, 0.18, 0.70, 0.22); 100];
    // Kick burst at 20 (low jumps while mid stays dominant/high).
    bins[20] = bin(0.93, 0.76, 0.68, 0.20);
    bins[21] = bin(0.88, 0.45, 0.69, 0.21);
    // Snare crack at 45 (mid jumps over guitar floor).
    bins[45] = bin(0.95, 0.18, 0.96, 0.26);
    bins[46] = bin(0.86, 0.18, 0.78, 0.23);
    // Cymbal/hat burst at 70 (high jumps).
    bins[70] = bin(0.90, 0.18, 0.68, 0.82);
    bins[71] = bin(0.86, 0.18, 0.69, 0.50);

    let lines = detect_bin_transients(&bins);
    let [kick, snare, hats] = transient_colors();
    assert_eq!(lines.len(), 3, "loud mix must yield exactly 3 discrete drum lines: {lines:?}");
    assert_eq!((lines[0].bin, lines[0].drum, lines[0].color), (20, 0, kick));
    assert_eq!((lines[1].bin, lines[1].drum, lines[1].color), (45, 1, snare));
    assert_eq!((lines[2].bin, lines[2].drum, lines[2].color), (70, 2, hats));
}

#[test]
fn tracks_shade_and_colours_parse() {
    assert_eq!(track_shade(Color32::WHITE), Color32::from_rgb(107, 107, 107));
    assert_eq!(hex_colour("#ff8000"), Some(Color32::from_rgb(255, 128, 0)));
    assert_eq!(hex_colour("red"), None);
}

/// A slider's head is full size and carries the number; its repeat is track-sized; its tail
/// is full size without the number; a circle is a head.
#[test]
fn slider_nodes_take_their_radii() {
    let points = [("circle", 0.0, 0), ("slider", 100.0, 1), ("slider", 200.0, 1), ("slider", 300.0, 1)];
    assert_eq!(node_radii(&points, 34.0), vec![(17.0, true), (17.0, true), (34.0 * 0.66 / 2.0, false), (17.0, false)]);
}

#[test]
fn wave_mipmap_handles_empty_tiny_and_odd_bin_counts() {
    assert_eq!(WaveMipmap::build(&[]).column_range(&[], 0, 0, 40.0), None);
    for len in [1usize, 2, 3, 5, 7, 17, 1023] {
        let bins: Vec<WaveBin> = (0..len)
            .map(|i| {
                let t = (i as f32 + 1.0) / (len as f32 + 1.0);
                bin(t * 0.9, t, 1.0 - t, 0.25)
            })
            .collect();
        let mip = WaveMipmap::build(&bins);
        for (a, b) in [(0, len), (0, 1), (len.saturating_sub(1), len), (1, len), (0, len + 5)] {
            let expected = column(&bins[a.min(len)..b.min(len)], 40.0);
            let actual = mip.column_range(&bins, a, b, 40.0);
            match (expected, actual) {
                (None, None) => {}
                (Some(e), Some(g)) => {
                    assert!((e.peak_l - g.peak_l).abs() < 1e-4, "len={len} {a}..{b}");
                    assert!((e.rms_l - g.rms_l).abs() < 1e-3, "len={len} {a}..{b}");
                    assert_eq!(e.colour, g.colour, "len={len} {a}..{b}");
                    assert_eq!(e.clipped, g.clipped, "len={len} {a}..{b}");
                }
                (e, g) => panic!("mismatch for len={len} {a}..{b}: {e:?} vs {g:?}"),
            }
        }
    }
}

#[test]
fn wave_fingerprint_distinguishes_same_length_waveforms() {
    let a = vec![bin(0.2, 1.0, 0.0, 0.0); 128];
    let b = vec![bin(0.8, 0.0, 1.0, 0.0); 128];
    assert_ne!(wave_fingerprint(&a), wave_fingerprint(&b));
    assert_eq!(wave_fingerprint(&a), wave_fingerprint(&a));
}

#[test]
fn points_fingerprint_distinguishes_length_kind_and_time_changes() {
    let a = [("circle", 1000.0, 0), ("slider", 2000.0, 1)];
    let b = [("circle", 1000.0, 0), ("circle", 2000.0, 1)];
    let c = [("circle", 1000.0, 0), ("slider", 2500.0, 1)];
    assert_eq!(points_fingerprint(&a), points_fingerprint(&a));
    assert_ne!(points_fingerprint(&a), points_fingerprint(&b));
    assert_ne!(points_fingerprint(&a), points_fingerprint(&c));
    assert_ne!(points_fingerprint(&a), points_fingerprint(&a[..1]));
}

#[test]
fn simultaneous_low_and_high_attacks_share_the_exact_time() {
    let mut bins = vec![bin(0., 0., 0., 0.); 25];
    bins[10] = bin(0.95, 0.92, 0.10, 0.90);
    let hits = detect_bin_transients(&bins);
    assert_eq!(hits.iter().map(|t| (t.bin, t.drum)).collect::<Vec<_>>(), [(10, 0), (10, 2)]);
}

#[test]
fn detect_bin_transients_classifies_snare_over_bass_as_snare_not_kick() {
    let mut bins = vec![bin(0.35, 0.30, 0.35, 0.15); 80];
    // Pure kick at bin 20: strong low jump, quiet mid/high.
    bins[20] = bin(0.92, 0.96, 0.25, 0.12);
    // Snare over bass at bin 45: low jumps slightly more than mid alone, while mid + high snap together.
    bins[45] = bin(0.90, 0.72, 0.68, 0.65);
    // Pure hat at bin 68: sharp high jump.
    bins[68] = bin(0.85, 0.18, 0.22, 0.98);
    let hits = detect_bin_transients(&bins);
    let [kick, snare, hats] = transient_colors();
    assert_eq!(hits.len(), 3, "expected 3 discrete drum transients: {hits:?}");
    assert_eq!((hits[0].bin, hits[0].drum, hits[0].color), (20, 0, kick));
    assert_eq!((hits[1].bin, hits[1].drum, hits[1].color), (45, 1, snare));
    assert_eq!((hits[2].bin, hits[2].drum, hits[2].color), (68, 2, hats));
}
