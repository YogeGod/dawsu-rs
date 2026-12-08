//! Single-precision radix-2 FFT used by the drum classifier (copy of `dawsu-application::waveform`).

/// In-place radix-2 Cooley-Tukey forward FFT on a power-of-two buffer of `(re, im)` pairs.
pub(crate) fn fft_radix2_inplace(buf: &mut [(f32, f32)]) {
    let n = buf.len();
    debug_assert!(n.is_power_of_two());
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            buf.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let half = len >> 1;
        let angle = -2.0 * std::f32::consts::PI / len as f32;
        let (w_len_im, w_len_re) = angle.sin_cos();
        for chunk in buf.chunks_exact_mut(len) {
            let (mut w_re, mut w_im) = (1.0_f32, 0.0_f32);
            for k in 0..half {
                let (u_re, u_im) = chunk[k];
                let (v_re, v_im) = chunk[k + half];
                let t_re = v_re * w_re - v_im * w_im;
                let t_im = v_re * w_im + v_im * w_re;
                chunk[k] = (u_re + t_re, u_im + t_im);
                chunk[k + half] = (u_re - t_re, u_im - t_im);
                let next_re = w_re * w_len_re - w_im * w_len_im;
                w_im = w_re * w_len_im + w_im * w_len_re;
                w_re = next_re;
            }
        }
        len <<= 1;
    }
}
