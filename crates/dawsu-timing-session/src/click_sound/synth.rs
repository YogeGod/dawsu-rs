use super::ClickKit;
use std::f32::consts::TAU;

const RATE: f32 = 48000.;

struct Hit {
    wave: Vec<f32>,
    pitch: f32,
    seed: u32,
}

impl Hit {
    // Time constants in ms. Sweep is the extra Hz at impact, falling
    // exponentially toward the resonant frequency over the first few ms.
    fn mode(&mut self, hz: f32, sweep: f32, decay: f32, amp: f32) {
        let fall = 0.0015 + decay * 0.00022;
        let mut env = amp;
        let r = (-1000. / (RATE * decay)).exp();
        for (i, x) in self.wave.iter_mut().enumerate() {
            let t = i as f32 / RATE;
            let cycles = if sweep == 0. { hz * t } else { hz * t + sweep * fall * (1. - (-t / fall).exp()) };
            *x += env * (TAU * self.pitch * cycles).cos();
            env *= r;
        }
    }

    // A noisy strike through a damped resonator. Keep the centre below
    // 20 kHz even at +12 st. Each strike has its own deterministic grains.
    fn grains(&mut self, delay: usize, hz: f32, width: f32, decay: f32, amp: f32) {
        let (sin, cos) = (TAU * hz * self.pitch / RATE).sin_cos();
        let r = (-TAU * width * self.pitch / RATE).exp();
        let mut env = amp * (1. - r * r).sqrt();
        let fade = (-1000. / (RATE * decay)).exp();
        let (mut a, mut b) = (0., 0.);
        for x in &mut self.wave[delay * 48..] {
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 17;
            self.seed ^= self.seed << 5;
            let noise = self.seed as i32 as f32 / i32::MAX as f32;
            (a, b) = (noise + r * (a * cos - b * sin), r * (a * sin + b * cos));
            *x += env * a;
            env *= fade;
        }
    }

    fn hat(&mut self, brightness: f32, decay: f32) {
        self.grains(0, 6900. * brightness, 1750., decay, 1.);
        self.grains(0, 9300., 950., decay * 0.68, 0.65);
        for hz in [4130., 5471., 6343., 7849.] {
            self.mode(hz * brightness, 0., decay * 0.83, 0.13);
        }
    }

    fn finish(mut self) -> Vec<f32> {
        // Remove the finite burst's mean under a taper so neither DC
        // correction nor the resonances leave a step at the cut.
        let last = (self.wave.len() - 1) as f32;
        let taper = |i: usize| (5. * (1. - i as f32 / last)).min(1.).powi(2);
        let mut weight = 0.;
        let mut sum = 0.;
        for (i, &v) in self.wave.iter().enumerate() {
            weight += taper(i);
            sum += v * taper(i);
        }
        let mut peak = 0_f32;
        let mut energy = 0.;
        for (i, v) in self.wave.iter_mut().enumerate() {
            *v = (*v - sum / weight) * taper(i);
            peak = peak.max(v.abs());
            energy += *v * *v;
        }
        // Keep long ringing voices from dominating short ticks. Classic
        // has about 11 summed squared samples at its original gain.
        let scale = (0.54 / peak).min((17. / energy).sqrt());
        for v in &mut self.wave {
            *v *= scale;
        }
        self.wave
    }
}

pub(super) fn render(kit: ClickKit, n: usize, pitch: f32) -> Vec<f32> {
    use ClickKit::*;
    let ms = match kit {
        Classic => unreachable!(),
        Block => [14, 17, 20, 24],
        Clave => [12, 17, 21, 26],
        Rim => [23, 29, 34, 41],
        Oak => [16, 19, 23, 28],
        Stick => [9, 11, 14, 17],
        Spring => [55, 68, 76, 88],
        Bell => [83, 99, 118, 143],
        Hat => [28, 35, 46, 57],
        Shaker => [30, 32, 35, 38],
        Tambourine => [90, 103, 116, 129],
        DrumKit => [74, 151, 46, 138],
        Tom => [61, 54, 47, 38],
        Digital => [25, 30, 35, 41],
        Pulse => [2, 3, 4, 5],
    }[n];
    let mut h = Hit { wave: vec![0.; ms * 48], pitch, seed: 0x73c2_4d81 ^ ((n as u32 + 1) * 7919) };
    let d = ms as f32 / 5.;
    let f = n as f32;
    match kit {
        Classic => unreachable!(),
        Block => {
            let root = [1510., 1820., 2260., 2750.][n];
            h.mode(root, 110., d, 1.);
            h.mode(root * 1.73, 0., d * 0.68, 0.42);
            h.grains(0, 3200., 1200., 0.8, 0.74);
        }
        Clave => {
            let root = [970., 1250., 1570., 1990.][n];
            h.mode(root, 46., d, 1.);
            h.mode(root * 2.39, 0., d * 0.48, 0.18);
        }
        Rim => {
            h.grains(0, 2800. + 550. * f, 2100., d * 0.56, 1.3);
            h.mode(520. + 108. * f, 195., d, 0.45);
            h.mode(1740. + 320. * f, 0., d * 0.82, 0.7);
        }
        Oak => {
            h.mode(640. + 145. * f, 190., d, 0.93);
            h.mode(1310. + 340. * f, 60., d * 0.59, 0.58);
            h.grains(0, 1470., 580., 1.4, 1.);
        }
        Stick => {
            h.mode(3240. + 470. * f, 0., d, 0.58);
            h.mode(5580. + 630. * f, 0., d * 0.63, 0.39);
            h.grains(0, 4800., 1700., 1.1, 1.1);
        }
        Spring => {
            let root = 890. + 280. * f;
            h.mode(root, 730., d, 0.85);
            h.mode(root * 1.08, 490., d * 0.85, 0.58);
            h.mode(root * 2.67, 90., d * 0.5, 0.38);
            h.grains(0, 4700., 820., 1.7, 0.86);
        }
        Bell => {
            let root = [487., 582., 699., 812.][n];
            h.mode(root, 0., d, 0.95);
            h.mode(root * 1.487, 0., d * 1.12, 0.83);
            h.mode(root * 3.23, 0., d * 0.28, 0.38);
            h.grains(0, 3150., 1100., 1.8, 0.37);
        }
        Hat => h.hat(0.82 + 0.08 * f, d),
        Shaker => {
            for (delay, amp) in [(0, 0.8), (3, 1.), (7, 0.81), (12, 0.43)] {
                h.grains(delay, 7100. + 740. * f, 830. + 170. * f, d * 0.72, amp);
            }
        }
        Tambourine => {
            h.mode(405. + 75. * f, 140., 4., 0.55);
            for hz in [3050., 3821., 5460., 7130.] {
                h.mode(hz + 210. * f, 0., d, 0.18);
                h.mode(hz + 210. * f + 37., 0., d * 0.78, 0.16);
            }
            for (delay, amp) in [(0, 1.), (6, 0.73), (15, 0.56), (27, 0.3)] {
                h.grains(delay, 5700. + 620. * f, 780., d * 0.67, amp);
            }
        }
        DrumKit => match n {
            0 => {
                h.mode(209., 120., 11., 0.75);
                h.mode(348., 45., 8., 0.43);
                h.grains(0, 3190., 1900., d, 1.24);
            }
            1 => h.hat(0.89, d),
            2 => h.hat(1.09, d),
            _ => {
                h.mode(74., 225., d, 1.);
                h.mode(147., 338., 8., 0.32);
                h.grains(0, 2370., 980., 1.9, 0.42);
            }
        },
        Tom => {
            let root = 209. + 56. * f;
            h.mode(root, 121., d, 1.);
            h.mode(root * 1.59, 112., d * 0.58, 0.4);
            h.grains(0, 1320., 580., 1.5, 0.39);
        }
        Digital => {
            let root = [638., 803., 1020., 1310.][n];
            for (harmonic, amp) in [(1., 1.), (3., 0.53), (5., 0.31), (7., 0.16)] {
                h.mode(root * harmonic, 0., d, amp);
            }
        }
        Pulse => {
            h.mode(1420. + 600. * f, 380., d, 1.);
            h.grains(0, 2600. + 850. * f, 2000., d * 0.45, 0.67);
        }
    }
    h.finish()
}
