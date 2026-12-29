//! S1 view_bars/features. The frame clock starts afresh at every selected beat.
use super::{Audio, tables::Spectrum};
use crate::analysis::numeric::{median, percentile, resample};

pub(super) const TONES: usize = 123;
type Band = [f32; 8];
pub(super) type Pitch = [f32; TONES];
pub(super) struct Sound {
    pub ix: Vec<usize>,
    pub snap: Vec<Band>,
    pub impact: Vec<Band>,
    pub grid: Vec<[f32; 64]>,
    pub rhythm: Vec<[f32; 64]>,
    pub tone: Vec<[Pitch; 4]>,
}

fn clock(t: &[f64]) -> Vec<usize> {
    let d: Vec<_> = t.windows(2).map(|p| p[1] - p[0]).collect();
    let mut ix = Vec::new();
    for (i, &step) in d.iter().enumerate() {
        let mut near: [f64; 9] = std::array::from_fn(|j| d[(i + j).saturating_sub(4).min(d.len() - 1)]);
        near.sort_unstable_by(f64::total_cmp);
        if step >= near[4] / 3. {
            ix.push(i)
        }
    }
    ix.push(t.len() - 1);
    ix
}

fn bands<const N: usize>(fft: &mut Spectrum, x: &[f32], center: isize, cuts: &[usize]) -> [f32; N] {
    if center < 0 || center as usize >= x.len() {
        return [0.; N];
    }
    let power = fft.at(x, center);
    std::array::from_fn(|j| power[cuts[j]..cuts[j + 1]].iter().sum::<f32>().sqrt())
}

pub(super) fn normalize(row: &mut [f32]) {
    let norm = row.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-8);
    for v in row {
        *v /= norm
    }
}

fn tones(x: &[f32], u: &[f64], d: &[f64], cancel: &dyn Fn() -> bool) -> Option<Vec<[Pitch; 4]>> {
    let mut fft = Spectrum::new(2048, true);
    let mut cuts: Vec<_> = (0..162).map(|j| (38. * 2f64.powf(j as f64 / 24.) / 7.8125).ceil() as usize).collect();
    cuts.dedup();
    debug_assert_eq!(cuts.len(), TONES + 1);
    let mut tone = Vec::with_capacity(u.len());
    let mut scale = [0f32; TONES];
    for (&t, &length) in u.iter().zip(d) {
        if cancel() {
            return None;
        }
        let frames = [0.14, 0.36, 0.61, 0.84].map(|f| {
            let center = (16. * (t + f * length)).round_ties_even() as isize;
            let row: Pitch = bands(&mut fft, x, center, &cuts);
            for (s, v) in scale.iter_mut().zip(row) {
                *s += v
            }
            row
        });
        tone.push(frames);
    }
    let scale = scale.map(|v| (v / (4 * u.len()) as f32).max(1e-5));
    for row in tone.iter_mut().flatten() {
        for (v, s) in row.iter_mut().zip(scale) {
            *v = (*v / s).sqrt()
        }
        normalize(row);
    }
    Some(tone)
}

pub(super) fn extract(audio: Audio<'_>, t: &[f64], cancel: &dyn Fn() -> bool) -> Option<Sound> {
    let ix = clock(t);
    let u: Vec<_> = ix.iter().map(|&i| t[i]).collect();
    let mut d: Vec<_> = u.windows(2).map(|p| p[1] - p[0]).collect();
    d.push(if d.is_empty() { 500. } else { median(&d[d.len().saturating_sub(8)..]) });
    let mono = if audio.channels == 1 {
        None
    } else {
        Some(audio.samples.chunks_exact(audio.channels).map(|r| r.iter().sum::<f32>() / audio.channels as f32).collect::<Vec<_>>())
    };
    let x = resample(mono.as_deref().unwrap_or(audio.samples), 16000, audio.rate as usize);
    drop(mono);
    let cuts = [30f64, 90., 175., 350., 700., 1400., 2800., 5000., 7800.].map(|v| (v / 15.625).ceil() as usize);
    let mut fft = Spectrum::new(1024, true);
    let mut origins = Vec::with_capacity(u.len());
    let mut energy: Vec<Band> = Vec::new();
    for (&time, &step) in u.iter().zip(&d) {
        if cancel() {
            return None;
        }
        origins.push(energy.len() + 12);
        let center = (16. * time).round_ties_even() as isize;
        let last = (step * (7. / 8. + 2. / 40.) / 12.).ceil().max(10.) as isize;
        for i in -12..=last {
            energy.push(bands(&mut fft, &x, center + i * 192, &cuts))
        }
    }
    let scale: Band = std::array::from_fn(|j| {
        let column: Vec<_> = energy.iter().map(|row| row[j] as f64).collect();
        percentile(&column, 90.).max(1e-6) as f32
    });
    for row in &mut energy {
        for (v, s) in row.iter_mut().zip(scale) {
            *v = (10. * *v / s).ln_1p()
        }
    }
    let mut flux = vec![[0f32; 8]; energy.len()];
    for i in 2..energy.len() {
        flux[i] = std::array::from_fn(|j| (energy[i][j] - energy[i - 2][j]).max(0.))
    }
    let mut snap = Vec::new();
    let mut impact = Vec::new();
    let mut grid = Vec::new();
    let mut rhythm = Vec::new();
    for (&o, &step) in origins.iter().zip(&d) {
        snap.push(std::array::from_fn(|j| flux[o - 4..o + 6].iter().map(|r| r[j]).fold(0., f32::max)));
        impact.push(std::array::from_fn(|j| {
            let mean = |start: usize| energy[start..start + 9].iter().map(|r| r[j]).sum::<f32>() / 9.;
            mean(o + 2) - mean(o - 10)
        }));
        let mut levels = [0f32; 64];
        let mut rises = [0f32; 64];
        for h in 0..8 {
            for k in -2..=2 {
                let pos = o as f64 + step * (h as f64 / 8. + k as f64 / 40.) / 12.;
                let lo = pos.floor() as usize;
                let hi = pos.ceil() as usize;
                let mix = (pos - lo as f64) as f32;
                for j in 0..8 {
                    let at = |a: &[Band]| a[lo][j] + mix * (a[hi][j] - a[lo][j]);
                    levels[h * 8 + j] += at(&energy);
                    rises[h * 8 + j] = rises[h * 8 + j].max(at(&flux));
                }
            }
        }
        grid.push(levels.map(|v| v / 5.));
        rhythm.push(rises);
    }
    drop(energy);
    drop(flux);
    let tone = tones(&x, &u, &d, cancel)?;
    Some(Sound { ix, snap, impact, grid, rhythm, tone })
}
