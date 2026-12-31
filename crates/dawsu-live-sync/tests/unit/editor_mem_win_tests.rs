use super::*;

#[test]
fn ptr_add_rejects_low_addresses_and_u32_overflow() {
    assert_eq!(ptr_add(0, 0x10), None);
    assert_eq!(ptr_add(0xFFFF, 4), None);
    assert_eq!(ptr_add(u32::MAX - 4, 8), None);
    assert_eq!(ptr_add(0x2000_0000, 0xE0), Some(0x2000_00E0));
}
