use super::*;

#[test]
fn the_save_pack_has_its_17_files() {
    assert_eq!(save_pack_files().len(), 17);
}
