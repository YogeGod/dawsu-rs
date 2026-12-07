//! R-UX-EXPORT-CLEANUP-SMOKE: Export's review lists the stale dawsu! mix it will move out of the
//! mapset, and after the write the result row names the file it archived.

use super::{build_harness, click_menu_item, copy_synthetic_multi_diff, open_copied_map, step_until};
use dawsu_application::export_manifest;
use dawsu_test_support::Scratch;
use egui_kittest::kittest::Queryable;
use std::fs;
use std::time::Duration;

const STALE: &str = "dawsu-mix-old.wav";
const STALE_BYTES: &[u8] = b"RIFFold";

#[test]
fn export_lists_the_stale_mix_and_names_it_once_archived() {
    let scratch = Scratch::new("kittest-export-cleanup");
    let (source, target) = copy_synthetic_multi_diff(&scratch);
    let mapset = source.parent().unwrap().to_path_buf();
    let stale = mapset.join(STALE);
    fs::write(&stale, STALE_BYTES).unwrap();
    // An earlier dawsu! export owns the mix (same bytes), and no difficulty uses it any more.
    let data_root = scratch.path("data");
    let mut manifest = export_manifest::load_manifest(&data_root, &mapset);
    manifest.owned_samples.insert(STALE.into(), dawsu_foundation::digest::sha256_hex(STALE_BYTES));
    export_manifest::save_manifest(&data_root, &mapset, &manifest).unwrap();

    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    click_menu_item(&mut harness, "File", "Export…");
    step_until(&mut harness, Duration::from_secs(10), |n| {
        let st = n.app.export_status();
        !st.running && !st.waiting && st.preview.is_some()
    });
    harness.run_steps(3);

    // Preview: the review lists the mix under its heading; previewing moves nothing.
    let planned = harness.state().app.export_status().preview.unwrap().stale_cleanup.clone();
    assert_eq!(planned.stale_mixes, vec![STALE.to_string()], "{planned:?}");
    for label in ["Moved out of the mapset", "Stale dawsu! mixes", STALE] {
        assert!(harness.query_by_label(label).is_some(), "the review shows {label}");
    }
    assert!(stale.is_file(), "previewing moves nothing");

    // Export: the write runs, the clean-up archives the mix, and the result row names it.
    harness.get_by_label("Export 1 difficulty").click();
    step_until(&mut harness, Duration::from_secs(10), |n| {
        let st = n.app.export_status();
        st.written == Some(1) && !st.cleaning_up && st.cleanup.is_some()
    });
    harness.run_steps(3);
    let report = harness.state().app.export_status().cleanup.unwrap().clone();
    assert_eq!(report.moved_to_removed, vec![STALE.to_string()], "{report:?}");
    assert!(harness.query_by_label(&format!("Archived: {STALE}")).is_some(), "the result row names the archived mix");
    assert!(!stale.is_file(), "the mix left the mapset");
    assert!(target.is_file());
}
