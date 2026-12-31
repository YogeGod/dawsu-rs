//! R-UX-EXPORT-CLEANUP-SMOKE: Export names the old dawsu! file it moves out of the mapset before
//! it does so.

use super::{build_harness, copy_synthetic_multi_diff, open_copied_map, step_until};
use crate::export::smoke::{ONE, export, open_export};
use dawsu_application::export_manifest;
use dawsu_test_support::Scratch;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::time::Duration;

const STALE: &str = "dawsu-mix-old.wav";
const STALE_BYTES: &[u8] = b"RIFFold";

#[test]
fn export_names_the_old_mix_and_moves_it_out() {
    let scratch = Scratch::new("kittest-export-cleanup");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let mapset = source.parent().unwrap().to_path_buf();
    let stale = mapset.join(STALE);
    fs::write(&stale, STALE_BYTES).unwrap();
    // An earlier dawsu! export owns the mix (same bytes), and no difficulty uses it any more.
    let data_root = scratch.path("data");
    let mut manifest = export_manifest::ExportOwnershipManifest { version: export_manifest::MANIFEST_VERSION, ..Default::default() };
    manifest.owned_samples.insert(STALE.into(), dawsu_foundation::digest::sha256_hex(STALE_BYTES));
    export_manifest::save_manifest(&data_root, &mapset, &manifest).unwrap();

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);

    // The fold names it; the check moves nothing.
    let planned = harness.state().app.export_status().preview.unwrap().stale_cleanup.clone();
    assert_eq!(planned.stale_mixes, vec![STALE.to_string()], "{planned:?}");
    harness.get_by_label("What gets written").click();
    harness.run_steps(12);
    for label in ["Old dawsu! files moved out", STALE] {
        assert!(harness.query_by_label(label).is_some(), "the fold shows {label}");
    }
    assert!(stale.is_file(), "the check moves nothing");

    export(&mut harness, ONE);
    step_until(&mut harness, Duration::from_secs(10), |n| !n.app.is_busy() && !n.app.export_status().cleaning_up && !stale.is_file());
    assert!(target.is_file());
}
