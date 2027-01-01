//! The radix-2 FFT (3.1.4's `DrumOnsets.Fft`), checked against a naive DFT.

use dawsu_foundation::fft::fft;
use std::f64::consts::PI;

fn close(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
}

#[test]
fn matches_a_naive_dft() {
    let n = 128;
    let input: Vec<(f64, f64)> = (0..n).map(|i| (((i * 7919) % 101) as f64 / 50.0 - 1.0, ((i * 104_729) % 37) as f64 / 18.0 - 1.0)).collect();
    let mut re: Vec<f64> = input.iter().map(|v| v.0).collect();
    let mut im: Vec<f64> = input.iter().map(|v| v.1).collect();
    fft(&mut re, &mut im);
    for k in 0..n {
        let (mut sr, mut si) = (0.0, 0.0);
        for (t, (xr, xi)) in input.iter().enumerate() {
            let angle = -2.0 * PI * (k * t) as f64 / n as f64;
            sr += xr * angle.cos() - xi * angle.sin();
            si += xr * angle.sin() + xi * angle.cos();
        }
        assert!(close(re[k], sr, 1e-9) && close(im[k], si, 1e-9), "bin {k}");
    }
}
