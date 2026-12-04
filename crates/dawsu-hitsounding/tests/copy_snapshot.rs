//! Copy-output characterisation (P3-01 S0): the target `.osu` bytes and the plan's side outputs
//! for fixed save-pack pairs under Merge, LaterWins and slider audio, compared with committed
//! snapshots in `tests/fixtures/copy-snapshots/`. The lazer oracle has no copy cases, so this pins
//! Copy's output across refactors. Regenerate only for an intended output change:
//! `DAWSU_BLESS_COPY_SNAPSHOTS=1 cargo test -p dawsu-hitsounding --test copy_snapshot`.

use dawsu_hitsounding::copy::{copy_hitsounds, CopyCollisionPolicy, CopyMode, CopyOptions, CopyOutcome, TargetOutcome, TargetPlan};
use dawsu_hitsounding::{decompile, Decompiled};
use dawsu_osu_format::OsuFile;
use dawsu_test_support::{save_pack_bytes, workspace_root};
use std::fmt::Write as _;

fn plan(source: &str, target: &str, options: &CopyOptions) -> TargetPlan {
    let source_file = OsuFile::read(save_pack_bytes(source)).file;
    let target_file = OsuFile::read(save_pack_bytes(target)).file;
    let source_hs = match decompile(&source_file, &[], &|| false, &mut |_, _| {}) {
        Decompiled::Done(h) => h,
        other => panic!("{source}: {other:?}"),
    };
    match copy_hitsounds(&source_hs, &source_file, std::slice::from_ref(&target_file), &[], options, &|| false, &mut |_, _| {}) {
        CopyOutcome::Targets(mut t) => match t.remove(0) {
            TargetOutcome::Planned(p) => *p,
            other => panic!("{target}: {other:?}"),
        },
        other => panic!("{target}: {other:?}"),
    }
}

/// Everything the plan reports besides the file, one item per line.
fn side_outputs(p: &TargetPlan) -> String {
    let mut out = String::new();
    let counts = (p.matched, p.changed, p.kept_from_silent, p.merged, p.muted, p.fallback_applied);
    writeln!(out, "matched,changed,kept_from_silent,merged,muted,fallback_applied: {counts:?}").unwrap();
    for d in &p.dropped {
        writeln!(out, "dropped {d:?}").unwrap();
    }
    for c in &p.collisions {
        writeln!(out, "collision {c:?}").unwrap();
    }
    for s in &p.slider_placements {
        writeln!(out, "slider {s:?}").unwrap();
    }
    for pr in &p.problems {
        writeln!(out, "problem {pr:?}").unwrap();
    }
    out
}

fn check(name: &str, source: &str, target: &str, options: &CopyOptions) -> (Vec<u8>, String) {
    let p = plan(source, target, options);
    let dir = workspace_root().join("tests").join("fixtures").join("copy-snapshots");
    let (osu_path, txt_path) = (dir.join(format!("{name}.osu")), dir.join(format!("{name}.txt")));
    let (bytes, side) = (p.file.to_bytes(), side_outputs(&p));
    if std::env::var_os("DAWSU_BLESS_COPY_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&osu_path, &bytes).unwrap();
        std::fs::write(&txt_path, &side).unwrap();
        return (bytes, side);
    }
    let want = std::fs::read(&osu_path).unwrap_or_else(|e| panic!("{name}.osu: {e}"));
    assert!(bytes == want, "{name}: copied .osu bytes differ from the snapshot");
    let want_side = std::fs::read_to_string(&txt_path).unwrap_or_else(|e| panic!("{name}.txt: {e}"));
    assert_eq!(side, want_side, "{name}: plan side outputs differ from the snapshot");
    (bytes, side)
}

const CATALYST: (&str, &str) = ("owner/catalyst-hitsound-diff.osu", "owner/catalyst-impetus-std.osu");
const CUSTOM: (&str, &str) = ("synthetic/custom-samples-and-edges.osu", "synthetic/bom-crlf-v14.osu");

#[test]
fn a_real_hitsound_diff_onto_its_mapset_difficulty() {
    // Every source moment has an exact target here, so only the Merge default is pinned.
    check("catalyst-merge", CATALYST.0, CATALYST.1, &CopyOptions::default());
}

#[test]
fn merge_and_later_wins_differ_where_two_source_times_share_a_target() {
    // At 250 ms the slider repeats at 1357 and 1714 ms both go to the target's 1500 ms edge.
    let merge = CopyOptions { leniency: 250.0, ..CopyOptions::default() };
    let later_wins = CopyOptions { collision_policy: CopyCollisionPolicy::LaterWins, ..merge.clone() };
    let merged = check("custom-samples-merge", CUSTOM.0, CUSTOM.1, &merge);
    let later = check("custom-samples-later-wins", CUSTOM.0, CUSTOM.1, &later_wins);
    assert!(merged != later, "LaterWins gives the same output as Merge");
}

#[test]
fn slider_ticks_and_slides_take_unmatched_source_hits() {
    // Slider audio only runs in Overwrite only defined (`copy_slider::plan`).
    let defined = CopyOptions { mode: CopyMode::OverwriteOnlyDefined, ..CopyOptions::default() };
    let slider_audio = CopyOptions { copy_to_slider_ticks: true, copy_to_slider_slides: true, ..defined.clone() };
    let slider = check("custom-samples-slider-audio", CUSTOM.0, CUSTOM.1, &slider_audio);
    let plain = plan(CUSTOM.0, CUSTOM.1, &defined);
    assert!(slider != (plain.file.to_bytes(), side_outputs(&plain)), "slider audio changes nothing");
}
