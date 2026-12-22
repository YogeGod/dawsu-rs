//! Edit › Remove unused sounds…: the list, the ticks and Remove, on a copied map.

use super::{build_harness, copy_fixture_map, open_copied_map, settle_jobs};
use dawsu_test_support::Scratch;
use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};

#[test]
fn unused_files_are_listed_ticked_and_removed_only_when_asked() {
    let scratch = Scratch::new("kittest-unused-sounds");
    let map = copy_fixture_map(&scratch, "synthetic/custom-samples-and-edges.osu", "dawsu! - Unused (Tests) [Test].osu");
    let folder = map.parent().unwrap().to_path_buf();
    let wav = dawsu_application::sample_checks::encode_pcm16_wav(&[0.3; 2_400], 44_100, 1).unwrap();
    for name in ["old kick.wav", "spare hat.wav"] {
        std::fs::write(folder.join(name), &wav).unwrap();
    }
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, map);
    settle_jobs(&mut harness, "after opening");
    harness.state_mut().app.command("removeUnusedSounds");
    for _ in 0..100 {
        harness.run_steps(2);
        if harness.query_by_label("old kick.wav").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // The window grows when the list arrives: click only once it stands still.
    harness.run_steps(6);
    harness.get_by_label("spare hat.wav").click();
    harness.run_steps(2);
    assert!(harness.query_by_label("Remove 1").is_some(), "one file is ticked");
    assert!(folder.join("old kick.wav").is_file(), "listing removes nothing");
    if crate::mockups::wanted(crate::mockups::selector().as_deref(), "unused-sounds") {
        std::fs::create_dir_all(crate::mockups::gallery_dir()).unwrap();
        harness.render().unwrap().save(crate::mockups::gallery_dir().join("unused-sounds.png")).unwrap();
    }
    harness
        .query_all_by_role(egui::accesskit::Role::Button)
        .find(|b| b.accesskit_node().label().is_some_and(|l| l.starts_with("Remove ")))
        .expect("Remove")
        .click();
    harness.run_steps(3);
    assert!(harness.state().app.error().is_none(), "{:?}", harness.state().app.error());
    assert!(!folder.join("old kick.wav").exists());
    assert!(folder.join("spare hat.wav").is_file(), "an unticked file stays");
    assert!(harness.query_by_label("Remove unused sounds").is_none(), "the window closed");
}
