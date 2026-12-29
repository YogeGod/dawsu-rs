//! Reuse foundation's bit reversal and twiddle recurrence across equal-sized windows.
use dawsu_foundation::fft::twiddles;

pub(super) struct Plan {
    swaps: Vec<(usize, usize)>,
    stages: Vec<Vec<(f64, f64)>>,
}

impl Plan {
    pub(super) fn new(n: usize) -> Self {
        assert!(n.is_power_of_two());
        let swaps = (1..n)
            .filter_map(|i| {
                let j = i.reverse_bits() >> n.leading_zeros().saturating_add(1);
                (i < j).then_some((i, j))
            })
            .collect();
        let stages = (1..=n.ilog2()).map(|s| twiddles(1 << s).collect()).collect();
        Self { swaps, stages }
    }

    pub(super) fn run(&self, re: &mut [f64], im: &mut [f64]) {
        assert_eq!(re.len(), 1 << self.stages.len());
        assert_eq!(im.len(), re.len());
        for &(i, j) in &self.swaps {
            re.swap(i, j);
            im.swap(i, j);
        }
        for stage in &self.stages {
            let half = stage.len();
            for (r, i) in re.chunks_exact_mut(2 * half).zip(im.chunks_exact_mut(2 * half)) {
                let (ra, rb) = r.split_at_mut(half);
                let (ia, ib) = i.split_at_mut(half);
                for k in 0..half {
                    let (cr, ci) = stage[k];
                    let xr = rb[k] * cr - ib[k] * ci;
                    let xi = rb[k] * ci + ib[k] * cr;
                    rb[k] = ra[k] - xr;
                    ib[k] = ia[k] - xi;
                    ra[k] += xr;
                    ia[k] += xi;
                }
            }
        }
    }
}

#[test]
fn matches_foundation_bits_for_all_timing_windows() {
    for n in [256, 512, 1024, 2048, 4096, 8192] {
        let plan = Plan::new(n);
        for case in 0..3 {
            let mut re: Vec<_> = (0..n).map(|i| if case == 0 { f64::from(i == n / 3) } else { (i as f64).sin() }).collect();
            let mut im: Vec<_> = (0..n).map(|i| if case == 2 { (i as f64).cos() } else { 0. }).collect();
            let (mut r, mut j) = (re.clone(), im.clone());
            dawsu_foundation::fft::fft(&mut r, &mut j);
            plan.run(&mut re, &mut im);
            for (a, b) in re.iter().chain(&im).zip(r.iter().chain(&j)) {
                assert_eq!(a.to_bits(), b.to_bits(), "size {n}, case {case}");
            }
        }
    }
}
