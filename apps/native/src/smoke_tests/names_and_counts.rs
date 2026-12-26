//! Difficulty names with brackets, the start screen's counts and the words about Save.

use super::{build_harness, copy_synthetic_multi_diff, open_copied_map};
use crate::export::smoke::open_export;
use dawsu_test_support::Scratch;
use egui_kittest::kittest::Queryable;

#[test]
fn export_shows_a_difficulty_name_with_its_brackets() {
    let scratch = Scratch::new("kittest-export-brackets");
    let (source, hard) = copy_synthetic_multi_diff(&scratch);
    let text = std::fs::read_to_string(&hard).unwrap().replace("Version:Hard", "Version:[4K] Hard");
    std::fs::write(hard.with_file_name("dawsu! - Journey (Tests) [[4K] Hard].osu"), text).unwrap();
    std::fs::remove_file(hard).unwrap();
    let mut harness = build_harness(&scratch);
    open_copied_map(&mut harness, source);
    open_export(&mut harness);
    assert_eq!(harness.query_all_by_label("dawsu! - Journey (Tests) [[4K] Hard]").count(), 0, "the row does not show the whole file name");
    assert!(harness.query_all_by_label("[4K] Hard").next().is_some());
}
