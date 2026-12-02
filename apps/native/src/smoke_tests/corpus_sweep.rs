//! Phase 4 — Seeded random ranked-map sweep (`#[ignore]`, driven by `DAWSU_CORPUS`).
//!
//! Run against a read-only ranked beatmap corpus in release mode for speed:
//! `DAWSU_CORPUS="E:/path/to/corpus" DAWSU_CORPUS_COUNT=5 cargo test --release -p dawsu-native --bin dawsu-native smoke_tests::corpus_sweep -- --ignored --nocapture`
//! Replay a specific seed with `DAWSU_SEED=<seed>`.

use super::corpus_sampler::{
    StageOptions, corpus_index, replay_hint, resolve_corpus_count, resolve_seed, sample_paths,
    stage_mapset,
};
use super::{
    CRAMPED_SIZE, CTRL, Scratch, assert_label_in_viewport, assert_rect_in_viewport, build_harness,
    build_harness_with_size, click_menu_item, replace_focused_text, step_until, total_hits,
};
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Opens a staged map, returning `Ok(true)` if loaded as osu!standard, `Ok(false)` if cleanly
/// rejected as a non-osu!standard mode (taiko/catch/mania), and panicking on unexpected errors.
fn open_or_skip_non_standard(
    harness: &mut egui_kittest::Harness<'_, crate::Native>,
    path: PathBuf,
    hint: &str,
) -> bool {
    harness.state_mut().app.request_open(path);
    step_until(harness, Duration::from_secs(10), |n| {
        !n.app.is_busy() && (n.scene.is_some() || n.app.error().is_some())
    });
    harness.run_steps(2);
    if let Some(err) = harness.state().app.error() {
        if err.contains("osu!standard difficulties only") {
            return false;
        }
        panic!("[{hint}] unexpected error on open: {err}");
    }
    assert!(
        harness.state().scene.is_some(),
        "[{hint}] open finished without scene or error"
    );
    true
}

fn click_canvas(harness: &mut egui_kittest::Harness<'_, crate::Native>, pos: egui::Pos2) {
    harness.input_mut().events.push(egui::Event::PointerMoved(pos));
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(2);
}

/// Waits for Export preview to settle. Returns `Ok(true)` when a preview arrived,
/// `Ok(false)` when Export legitimately rejected a non-osu!standard sibling in a hybrid mapset,
/// and panics on timeout or unexpected errors.
fn wait_export_preview(harness: &mut egui_kittest::Harness<'_, crate::Native>, ctx: &str) -> bool {
    step_until(harness, Duration::from_secs(10), |n| {
        let st = n.app.export_status();
        !n.export.open || (!st.running && !st.waiting && (st.preview.is_some() || st.error.is_some()))
    });
    harness.run_steps(2);
    let st = harness.state().app.export_status();
    if st.preview.is_some() {
        return true;
    }
    if let Some(err) = st.error
        && err.contains("osu!standard difficulties only")
    {
        return false;
    }
    panic!(
        "{ctx}: export preview did not succeed (open={}, running={}, waiting={}, error={:?})",
        harness.state().export.open,
        st.running,
        st.waiting,
        st.error,
    );
}

fn find_empty_lane_click_point(harness: &egui_kittest::Harness<'_, crate::Native>) -> Option<egui::Pos2> {
    let view = &harness.state().view;
    let (row_idx, header_rect) = view.header_rects.first().copied()?;
    let lane_y = header_rect.center().y;
    let existing: Vec<f64> = harness
        .state()
        .lanes
        .rows
        .get(row_idx)
        .map(|r| r.hits_ms.clone())
        .unwrap_or_default();
    let base_ms = view.start_ms.max(0.0);
    // Probe a handful of on-screen timestamps until we find a gap away from existing hits.
    for step in 1..=20 {
        let candidate_ms = base_ms + f64::from(step) * 180.0;
        if existing.iter().any(|h| (*h - candidate_ms).abs() < 40.0) {
            continue;
        }
        let x = header_rect.right() + view.x_of(candidate_ms);
        if x > header_rect.right() + 16.0 && x < harness.ctx.content_rect().right() - 280.0 {
            return Some(egui::pos2(x, lane_y));
        }
    }
    Some(egui::pos2(header_rect.right() + 140.0, lane_y))
}

#[test]
#[ignore = "requires DAWSU_CORPUS pointing to a read-only ranked beatmap corpus"]
fn corpus_sweep_ui_journeys_on_ranked_maps() {
    let Some(pool) = corpus_index() else {
        eprintln!("[corpus_sweep] DAWSU_CORPUS is unset or not a directory; skipping.");
        return;
    };
    assert!(!pool.is_empty(), "DAWSU_CORPUS contained zero .osu files");

    let seed = resolve_seed();
    let count = resolve_corpus_count();
    let sampled = sample_paths(pool, count, seed);

    eprintln!(
        "[corpus_sweep] pool={} sampled={} seed={seed} (0x{seed:016x})",
        pool.len(),
        sampled.len()
    );
    for (idx, path) in sampled.iter().enumerate() {
        eprintln!("  [{}/{}] {}", idx + 1, sampled.len(), path.display());
    }

    let sweep_start = Instant::now();
    let mut slowest: Option<(Duration, PathBuf)> = None;

    for (idx, source) in sampled.iter().enumerate() {
        let hint = replay_hint(seed, count, source);
        let map_start = Instant::now();
        let scratch = Scratch::new(&format!("kittest-corpus-{idx}"));
        let staged = stage_mapset(&scratch, "mapset", source, StageOptions::default());
        let sibling_bytes_before: Vec<(PathBuf, Vec<u8>)> = staged
            .staged_siblings
            .iter()
            .map(|p| (p.clone(), fs::read(p).expect("read staged sibling")))
            .collect();

        // 1. Open in standard viewport (1600x900) and verify clean load (or clean non-std rejection).
        let mut harness = build_harness(&scratch);
        if !open_or_skip_non_standard(&mut harness, staged.staged_osu.clone(), &hint) {
            eprintln!(
                "  [skip non-std {}/{}] {:>5} ms | {}",
                idx + 1,
                sampled.len(),
                map_start.elapsed().as_millis(),
                staged.source_osu.display()
            );
            continue;
        }
        assert!(
            !harness.state().view.header_rects.is_empty(),
            "[{hint}] timeline must paint at least one lane header"
        );

        // 2. Real Draw -> Undo -> Redo -> Save round-trip on a painted lane.
        let hits_before = total_hits(harness.state());
        harness
            .get_by_role_and_label(egui::accesskit::Role::Button, "Draw")
            .click();
        harness.run_steps(2);
        assert_eq!(
            harness.state().app.tool(),
            dawsu_editor::tools::ToolKind::Draw,
            "[{hint}] clicking Draw pill must select Draw tool"
        );
        if let Some(pt) = find_empty_lane_click_point(&harness) {
            click_canvas(&mut harness, pt);
            let hits_after_draw = total_hits(harness.state());
            // Draw tool places a hit on empty snap targets and toggles off when snapping onto an
            // existing hit (e.g. single-lane maps under Snap-to-Objects). Either mutation must
            // dirty the map and round-trip through Undo -> Redo -> Save.
            if hits_after_draw != hits_before {
                assert!(
                    harness.state().app.is_dirty(),
                    "[{hint}] Draw edit must mark map dirty"
                );
                // Undo -> Redo -> Save to disk.
                harness.key_press_modifiers(CTRL, egui::Key::Z);
                harness.run_steps(2);
                assert_eq!(
                    total_hits(harness.state()),
                    hits_before,
                    "[{hint}] Ctrl+Z must undo drawn edit"
                );
                harness.key_press_modifiers(CTRL, egui::Key::Y);
                harness.run_steps(2);
                assert_eq!(
                    total_hits(harness.state()),
                    hits_after_draw,
                    "[{hint}] Ctrl+Y must redo drawn edit"
                );
                harness.key_press_modifiers(CTRL, egui::Key::S);
                step_until(&mut harness, Duration::from_secs(10), |n| {
                    !n.app.is_busy()
                        && (!n.app.is_dirty()
                            || n.app.save_problem_review()
                            || n.app.output_review().is_some()
                            || n.app.error().is_some())
                });
                harness.run_steps(2);
                // Some maps (e.g. a drawn hit placed between gameplay objects) legitimately open
                // Save problem review or Output review before writing; confirm via the real modal.
                let mut wrote_disk = !harness.state().app.is_dirty();
                if harness.state().app.save_problem_review() {
                    if harness.state().app.save_review_files().is_some() {
                        harness
                            .get_by_role_and_label(egui::accesskit::Role::Button, "Save")
                            .click();
                        step_until(&mut harness, Duration::from_secs(10), |n| {
                            !n.app.is_busy()
                                && (!n.app.is_dirty()
                                    || n.app.output_review().is_some()
                                    || n.app.error().is_some())
                        });
                        harness.run_steps(2);
                        wrote_disk = !harness.state().app.is_dirty();
                    } else {
                        harness
                            .get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
                            .click();
                        harness.run_steps(2);
                    }
                }
                if harness.state().app.output_review().is_some() {
                    harness
                        .get_by_role_and_label(egui::accesskit::Role::Button, "Write files")
                        .click();
                    step_until(&mut harness, Duration::from_secs(10), |n| {
                        !n.app.is_busy() && (!n.app.is_dirty() || n.app.error().is_some())
                    });
                    harness.run_steps(2);
                    wrote_disk = !harness.state().app.is_dirty();
                }
                assert!(
                    harness.state().app.error().is_none(),
                    "[{hint}] save failed: {:?}",
                    harness.state().app.error()
                );
                if wrote_disk {
                    let saved_bytes = fs::read(&staged.staged_osu)
                        .unwrap_or_else(|e| panic!("[{hint}] read saved .osu failed: {e}"));
                    assert!(!saved_bytes.is_empty(), "[{hint}] saved .osu must not be empty");
                    let saved_text = String::from_utf8_lossy(&saved_bytes);
                    assert!(
                        saved_text.contains("[HitObjects]"),
                        "[{hint}] saved .osu missing [HitObjects]"
                    );
                }
            }
        }
        harness.key_press(egui::Key::Num1);
        harness.run_steps(2);

        // 3. Command Palette typing isolation & Esc hygiene.
        let hits_before_palette = total_hits(harness.state());
        harness.key_press_modifiers(CTRL, egui::Key::K);
        harness.run_steps(3);
        assert!(harness.state().palette.is_open(), "[{hint}] Ctrl+K must open Palette");
        for q in ["delete", "z", "s"] {
            replace_focused_text(&mut harness, q);
            harness.step();
        }
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
        assert!(!harness.state().palette.is_open(), "[{hint}] Esc must close Palette");
        assert_eq!(
            total_hits(harness.state()),
            hits_before_palette,
            "[{hint}] Palette typing must not mutate beatmap"
        );

        // 4. Preferences (F1 -> tab switch -> Esc) & Workspace mode switching (Mixer, Keysounds, Start).
        harness.key_press(egui::Key::F1);
        harness.run_steps(3);
        assert!(harness.state().prefs.open, "[{hint}] F1 must open Preferences");
        harness
            .get_by_role_and_label(egui::accesskit::Role::Button, "Editor view")
            .click();
        harness.run_steps(2);
        harness.key_press(egui::Key::Escape);
        harness.run_steps(2);
        assert!(!harness.state().prefs.open, "[{hint}] Esc must close Preferences");

        harness
            .get_by_role_and_label(egui::accesskit::Role::Button, "Volume and Mixer")
            .click();
        harness.run_steps(3);
        assert!(
            harness.state().mixer_rect.is_some(),
            "[{hint}] Mixer drawer must paint"
        );
        harness
            .get_by_role_and_label(egui::accesskit::Role::Button, "Volume and Mixer")
            .click();
        harness.run_steps(2);

        harness
            .get_by_role_and_label(egui::accesskit::Role::Button, "Keysounds")
            .click();
        harness.run_steps(3);
        assert!(harness.state().keys_mode, "[{hint}] Keysounds pill must enter Keysounds mode");
        harness
            .get_by_role_and_label(egui::accesskit::Role::Button, "Hitsounds")
            .click();
        harness.run_steps(2);

        click_menu_item(&mut harness, "File", "Start screen");
        assert!(harness.state().start.home, "[{hint}] File -> Start screen must open Start");
        harness.key_press(egui::Key::Delete);
        harness.step();
        harness
            .get_by_role_and_label(egui::accesskit::Role::Button, "Resume editing")
            .click();
        harness.run_steps(2);
        assert!(!harness.state().start.home, "[{hint}] Resume editing must return to editor");
        assert_eq!(
            total_hits(harness.state()),
            hits_before_palette,
            "[{hint}] Delete on Start screen must not mutate hidden map"
        );

        // 5. Export Esc hygiene when sibling diffs exist (never touches siblings on Esc).
        if !staged.staged_siblings.is_empty() {
            click_menu_item(&mut harness, "File", "Export…");
            let _ = wait_export_preview(&mut harness, &hint);
            harness.key_press(egui::Key::Escape);
            harness.run_steps(2);
            assert!(!harness.state().export.open, "[{hint}] Esc must close Export");
        }
        for (sib, before) in &sibling_bytes_before {
            let after = fs::read(sib).expect("read sibling after sweep");
            assert_eq!(
                after, *before,
                "[{hint}] sibling {} must remain untouched",
                sib.display()
            );
        }
        assert!(
            harness.state().app.error().is_none(),
            "[{hint}] unexpected error after editor journeys: {:?}",
            harness.state().app.error()
        );

        // 6. Cramped viewport (1024x640) reachability check.
        let mut cramped = build_harness_with_size(&scratch, CRAMPED_SIZE);
        assert!(open_or_skip_non_standard(&mut cramped, staged.staged_osu.clone(), &hint));
        let vp = cramped.ctx.content_rect();
        assert_label_in_viewport(&cramped, "Export…", &format!("[{hint}] Export (1024x640)"));
        let mixer_btn = cramped
            .get_by_role_and_label(egui::accesskit::Role::Button, "Volume and Mixer")
            .rect();
        assert_rect_in_viewport(mixer_btn, vp, &format!("[{hint}] Mixer button (1024x640)"));
        assert!(
            cramped.state().app.error().is_none(),
            "[{hint}] unexpected error in cramped viewport: {:?}",
            cramped.state().app.error()
        );

        let elapsed = map_start.elapsed();
        eprintln!(
            "  [ok {}/{}] {:>5} ms | {}",
            idx + 1,
            sampled.len(),
            elapsed.as_millis(),
            staged.source_osu.display()
        );
        if slowest.as_ref().is_none_or(|(d, _)| elapsed > *d) {
            slowest = Some((elapsed, staged.source_osu));
        }
    }

    let total = sweep_start.elapsed();
    let avg_ms = total.as_millis() / sampled.len().max(1) as u128;
    if let Some((slow_dur, slow_path)) = slowest {
        eprintln!(
            "[corpus_sweep] DONE {} maps in {} ms (avg {} ms/map, slowest {} ms: {}) | seed={seed}",
            sampled.len(),
            total.as_millis(),
            avg_ms,
            slow_dur.as_millis(),
            slow_path.display()
        );
    }
}

#[test]
#[ignore = "requires DAWSU_CORPUS pointing to a read-only ranked beatmap corpus"]
fn corpus_sweep_export_write_on_ranked_multi_diff_maps() {
    let Some(pool) = corpus_index() else {
        eprintln!("[corpus_export_sweep] DAWSU_CORPUS is unset or not a directory; skipping.");
        return;
    };
    let seed = resolve_seed();
    let count = resolve_corpus_count();
    let sampled = sample_paths(pool, count, seed);
    let mut exported = 0usize;

    for (idx, source) in sampled.iter().enumerate() {
        let hint = replay_hint(seed, count, source);
        let scratch = Scratch::new(&format!("kittest-corpus-export-{idx}"));
        let staged = stage_mapset(&scratch, "mapset", source, StageOptions::default());
        if staged.staged_siblings.is_empty() {
            continue;
        }
        let mut harness = build_harness(&scratch);
        if !open_or_skip_non_standard(&mut harness, staged.staged_osu.clone(), &hint) {
            continue;
        }

        click_menu_item(&mut harness, "File", "Export…");
        if !wait_export_preview(&mut harness, &hint) {
            harness.key_press(egui::Key::Escape);
            harness.run_steps(2);
            continue;
        }

        let export_btn = harness
            .query_all_by_role(egui::accesskit::Role::Button)
            .find(|n| {
                !n.accesskit_node().is_disabled()
                    && n.accesskit_node()
                        .label()
                        .is_some_and(|l| l.starts_with("Export ") && l.contains("difficult"))
            });
        if let Some(btn) = export_btn {
            btn.click();
            step_until(&mut harness, Duration::from_secs(10), |n| {
                let st = n.app.export_status();
                !st.writing && st.written.is_some()
            });
            harness.run_steps(2);
            assert!(
                harness.state().app.error().is_none(),
                "[{hint}] Export raised error banner: {:?}",
                harness.state().app.error()
            );
            for sib in &staged.staged_siblings {
                let bytes = fs::read(sib)
                    .unwrap_or_else(|e| panic!("[{hint}] read exported target {} failed: {e}", sib.display()));
                assert!(!bytes.is_empty(), "[{hint}] exported target {} is empty", sib.display());
                let text = String::from_utf8_lossy(&bytes);
                assert!(
                    text.contains("[HitObjects]"),
                    "[{hint}] exported target {} missing [HitObjects]",
                    sib.display()
                );
            }
            exported += 1;
        }
    }
    eprintln!(
        "[corpus_export_sweep] DONE exported={exported}/{} | seed={seed}",
        sampled.len()
    );
}
