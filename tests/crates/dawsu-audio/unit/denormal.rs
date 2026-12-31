use super::*;

#[test]
fn denormal_guard_flushes_subnormals_and_restores_register() {
    #[cfg(target_arch = "x86_64")]
    let before = unsafe { read_mxcsr() };

    {
        let _guard = DenormalGuard::enter();
        let tiny = std::hint::black_box(f32::from_bits(1));
        assert_eq!(tiny + std::hint::black_box(0.0_f32), 0.0_f32);
        assert_eq!(tiny * std::hint::black_box(1.0_f32), 0.0_f32);
    }

    #[cfg(target_arch = "x86_64")]
    {
        let after = unsafe { read_mxcsr() };
        assert_eq!(after, before);
    }
}
