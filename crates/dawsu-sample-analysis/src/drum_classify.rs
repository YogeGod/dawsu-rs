//! Pure-Rust acoustic & filename drum sample classifier (no session state).
//!
//! `dawsu-application` builds the auto-detected Drum Map from these roles; the Sample Browser
//! tags samples with [`classify_sample_tag`].
use dawsu_audio::AudioClip;
use dawsu_foundation::{SampleIdentity, drum_kind::DrumKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DrumRole {
    Kick,
    Snare,
    Clap,
    HighTom,
    MidTom,
    FloorTom,
    ClosedHat,
    OpenHat,
    Ride,
    Crash,
    Rim,
    PedalHat,
    China,
    Splash,
    Perc,
}

impl DrumRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::Kick => "Kick",
            Self::Snare => "Snare",
            Self::Clap => "Clap",
            Self::ClosedHat => "Closed Hat",
            Self::OpenHat => "Open Hat",
            Self::HighTom => "High Tom",
            Self::MidTom => "Mid Tom",
            Self::FloorTom => "Floor Tom",
            Self::Crash => "Crash",
            Self::Ride => "Ride",
            Self::Rim => "Side Stick",
            Self::PedalHat => "Pedal Hat",
            Self::China => "China",
            Self::Splash => "Splash",
            Self::Perc => "Perc",
        }
    }

    pub fn midi_note(self) -> u8 {
        match self {
            Self::Kick => 36,
            Self::Snare => 38,
            Self::Clap => 39,
            Self::ClosedHat => 42,
            Self::OpenHat => 46,
            Self::HighTom => 50,
            Self::MidTom => 47,
            Self::FloorTom => 41,
            Self::Crash => 49,
            Self::Ride => 51,
            Self::Rim => 37,
            Self::PedalHat => 44,
            Self::China => 52,
            Self::Splash => 55,
            Self::Perc => 56,
        }
    }
}

/// Core kit slots included in an auto-detected Drum Map in canonical kit order:
/// Kick -> Snare/Clap -> Toms -> Hi-Hats -> Ride/Crash (with Perc appended if used).
pub const CORE_SLOTS: [DrumRole; 10] = [
    DrumRole::Kick,
    DrumRole::Snare,
    DrumRole::Clap,
    DrumRole::HighTom,
    DrumRole::MidTom,
    DrumRole::FloorTom,
    DrumRole::ClosedHat,
    DrumRole::OpenHat,
    DrumRole::Ride,
    DrumRole::Crash,
];

#[derive(Debug, Clone, Copy)]
pub enum ClassifiedRole {
    Fixed(DrumRole),
    GenericTom { pitch_hz: f32 },
}

#[derive(Debug, Clone, Copy)]
pub struct AcousticFeatures {
    pub decay_ms: f32,
    pub sub_low: f32,
    pub low_mid: f32,
    pub mid: f32,
    pub high_mid: f32,
    pub high: f32,
    pub centroid_hz: f32,
    pub peak_hz: f32,
    pub flatness: f32,
    pub zcr: f32,
    pub clap_peaks: usize,
    pub crest_factor: f32,
    /// Fraction of spectral power above 1.2 kHz in the late/tail windows (>= 23 ms after onset).
    /// High for snares (sustained wire rattle), near zero for kicks (even clicky metal kicks).
    pub tail_wire: f32,
    /// Zero-crossing rate in the tail window (18..80 ms after onset); low for kicks, high for snares.
    pub tail_zcr: f32,
}

pub fn filename_hint(identity: &SampleIdentity) -> Option<ClassifiedRole> {
    let raw = match identity {
        SampleIdentity::File(name) => name.as_str(),
        SampleIdentity::Standard { .. } => return None,
    };
    name_hint(raw)
}

pub fn name_hint(raw: &str) -> Option<ClassifiedRole> {
    hint_for_name(raw, true)
}

fn hint_for_name(raw: &str, ignore_osu_names: bool) -> Option<ClassifiedRole> {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let stem = base.rsplit_once('.').map_or(base, |(stem, _)| stem).to_ascii_lowercase();

    if stem.starts_with("dawsu-mix") || (ignore_osu_names && is_generic_osu_sample(&stem)) {
        return None;
    }

    role_hint(&stem, DrumKind::from_sample_name(&stem))
}

/// A dawsu! WAV title is a complete drum row name, including fractions and drum sizes.
pub fn title_hint(title: &str) -> Option<ClassifiedRole> {
    role_hint(&title.to_ascii_lowercase(), DrumKind::from_name(title))
}

fn role_hint(name: &str, kind: DrumKind) -> Option<ClassifiedRole> {
    let word = |words: &[&str]| name.split(|c: char| !c.is_ascii_alphanumeric()).any(|s| words.contains(&s.trim_end_matches(|c: char| c.is_ascii_digit())));
    let role = match kind {
        DrumKind::Other | DrumKind::HighTom | DrumKind::MidTom
            if word(&["lowtom", "lotom", "ltom", "tomlow"]) || (word(&["tom"]) && word(&["low", "lo"]) && !word(&["mid", "high", "hi", "rack"])) =>
        {
            DrumRole::FloorTom
        }
        DrumKind::Other | DrumKind::Fx => return None,
        DrumKind::HighTom if name.contains("rack") && name.split(|c: char| !c.is_ascii_digit()).any(|n| matches!(n.trim_start_matches('0'), "2" | "3")) => {
            DrumRole::MidTom
        }
        DrumKind::HighTom | DrumKind::MidTom if word(&["tom", "toms"]) && !word(&["rack", "high", "mid", "hi"]) => {
            return Some(ClassifiedRole::GenericTom { pitch_hz: 160.0 });
        }
        DrumKind::Kick => DrumRole::Kick,
        DrumKind::Snare => DrumRole::Snare,
        DrumKind::Rim => DrumRole::Rim,
        DrumKind::Clap => DrumRole::Clap,
        DrumKind::HighTom => DrumRole::HighTom,
        DrumKind::MidTom => DrumRole::MidTom,
        DrumKind::FloorTom => DrumRole::FloorTom,
        DrumKind::ClosedHat => DrumRole::ClosedHat,
        DrumKind::OpenHat => DrumRole::OpenHat,
        DrumKind::PedalHat => DrumRole::PedalHat,
        DrumKind::Ride => DrumRole::Ride,
        DrumKind::Crash => DrumRole::Crash,
        DrumKind::China => DrumRole::China,
        DrumKind::Splash => DrumRole::Splash,
        DrumKind::Perc => DrumRole::Perc,
    };
    Some(ClassifiedRole::Fixed(role))
}

fn is_generic_osu_sample(stem: &str) -> bool {
    let rest = stem.strip_prefix("normal-").or_else(|| stem.strip_prefix("soft-")).or_else(|| stem.strip_prefix("drum-"));
    let Some(rest) = rest else {
        return false;
    };
    let base = rest.trim_end_matches(|c: char| c.is_ascii_digit());
    matches!(base, "hitnormal" | "hitclap" | "hitwhistle" | "hitfinish" | "sliderslide" | "sliderwhistle" | "slidertick")
}

pub fn standard_fallback_role(identity: &SampleIdentity) -> Option<DrumRole> {
    use dawsu_foundation::{Hitsound, SampleSet, Sound};
    match identity {
        SampleIdentity::Standard { set, sound: Sound::Hit(sound), .. } => Some(match (set, sound) {
            (SampleSet::Drum | SampleSet::Normal, Hitsound::Normal) => DrumRole::Kick,
            (SampleSet::Soft, Hitsound::Normal) => DrumRole::ClosedHat,
            (SampleSet::Soft | SampleSet::Normal, Hitsound::Clap) => DrumRole::Snare,
            (SampleSet::Drum, Hitsound::Clap) => DrumRole::MidTom,
            (SampleSet::Drum, Hitsound::Finish) => DrumRole::FloorTom,
            (SampleSet::Soft | SampleSet::Normal, Hitsound::Finish) => DrumRole::Crash,
            (SampleSet::Drum, Hitsound::Whistle) => DrumRole::Ride,
            (SampleSet::Soft | SampleSet::Normal, Hitsound::Whistle) => DrumRole::Perc,
        }),
        SampleIdentity::File(_) => Some(DrumRole::Perc),
        _ => None,
    }
}

pub fn extract_features(clip: &AudioClip) -> Option<AcousticFeatures> {
    let channels = clip.channels.max(1);
    let sample_rate = clip.sample_rate.max(8000) as f32;
    let total_frames = clip.samples.len() / channels;
    if total_frames == 0 {
        return None;
    }

    let max_analyze_frames = total_frames.min((sample_rate * 2.0) as usize);
    let mut mono = Vec::with_capacity(max_analyze_frames);
    let mut peak = 0.0_f32;
    for f in 0..max_analyze_frames {
        let mut sum = 0.0_f32;
        for c in 0..channels {
            sum += clip.samples[f * channels + c];
        }
        let s = sum / channels as f32;
        peak = peak.max(s.abs());
        mono.push(s);
    }
    if peak < 1.0e-4 {
        return None;
    }

    let onset = mono.iter().position(|s| s.abs() >= peak * 0.1).unwrap_or(0);

    let crest_end = mono.len().min(onset + (sample_rate * 0.250) as usize);
    let crest_slice = &mono[onset..crest_end.max(onset + 1).min(mono.len())];
    let crest_mean_sq = crest_slice.iter().map(|s| s * s).sum::<f32>() / crest_slice.len().max(1) as f32;
    let crest_factor = if crest_mean_sq > 1.0e-12 { (peak / crest_mean_sq.sqrt()).clamp(1.0, 30.0) } else { 1.0 };

    // Measure effective -20 dB decay time via 10 ms hop RMS envelope.
    let win_10ms = ((sample_rate * 0.010) as usize).max(16);
    let hop_10ms = (win_10ms / 2).max(8);
    let mut env = Vec::new();
    let mut pos = onset;
    while pos < mono.len() {
        let end = (pos + win_10ms).min(mono.len());
        let mean_sq = mono[pos..end].iter().map(|s| s * s).sum::<f32>() / (end - pos) as f32;
        env.push(mean_sq.sqrt());
        pos += hop_10ms;
    }
    let (peak_env_idx, peak_env) = env.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, peak));
    let tail_thresh = peak_env * 0.1;
    let decay_steps = env
        .iter()
        .enumerate()
        .skip(peak_env_idx)
        .find(|&(_, &v)| v < tail_thresh)
        .map(|(i, _)| i.saturating_sub(peak_env_idx))
        .unwrap_or_else(|| env.len().saturating_sub(peak_env_idx));
    let decay_ms = (decay_steps * hop_10ms) as f32 * 1000.0 / sample_rate;

    // Count distinct transient bursts in first 45 ms (distinguishes Claps from single Snares).
    let win_3ms = ((sample_rate * 0.003) as usize).max(8);
    let max_burst_frames = mono.len().min(onset + (sample_rate * 0.045) as usize);
    let mut burst_env = Vec::new();
    let mut bpos = onset;
    while bpos < max_burst_frames {
        let end = (bpos + win_3ms).min(max_burst_frames);
        let rms = (mono[bpos..end].iter().map(|s| s * s).sum::<f32>() / (end - bpos) as f32).sqrt();
        burst_env.push(rms);
        bpos += (win_3ms / 2).max(4);
    }
    let burst_max = burst_env.iter().copied().fold(0.0_f32, f32::max);
    let mut clap_peaks = 0usize;
    if burst_max > 0.0 {
        let min_gap = ((sample_rate * 0.005) as usize / ((win_3ms / 2).max(4))).max(1);
        let mut last_peak_idx: Option<usize> = None;
        let mut min_since_peak = f32::MAX;
        for i in 1..burst_env.len().saturating_sub(1) {
            let v = burst_env[i];
            min_since_peak = min_since_peak.min(v);
            if v >= burst_max * 0.30 && v >= burst_env[i - 1] && v > burst_env[i + 1] {
                let separated = match last_peak_idx {
                    None => true,
                    Some(prev) => i - prev >= min_gap && min_since_peak <= v * 0.72,
                };
                if separated {
                    clap_peaks += 1;
                    last_peak_idx = Some(i);
                    min_since_peak = v;
                }
            }
        }
    }

    // Zero-crossing rate over the first 50 ms from onset, plus tail ZCR (18..80 ms) to distinguish
    // sustained snare-wire rattle from short kick beater clicks.
    let zcr_end = mono.len().min(onset + (sample_rate * 0.050) as usize);
    let zcr = if zcr_end > onset + 1 {
        let crossings = mono[onset..zcr_end].windows(2).filter(|w| (w[0] >= 0.0) != (w[1] >= 0.0)).count();
        crossings as f32 / (zcr_end - onset) as f32
    } else {
        0.0
    };
    let tail_start = (onset + (sample_rate * 0.018) as usize).min(mono.len());
    let tail_end = (onset + (sample_rate * 0.080) as usize).min(mono.len());
    let tail_zcr = if tail_end > tail_start + 16 {
        let crossings = mono[tail_start..tail_end].windows(2).filter(|w| (w[0] >= 0.0) != (w[1] >= 0.0)).count();
        crossings as f32 / (tail_end - tail_start) as f32
    } else {
        zcr
    };

    // Average power spectrum across up to 4 overlapping 2048-point Hann windows, while also
    // accumulating tail windows (w >= 2, >= 23 ms post-onset) separately for snare-wire sustain.
    const N: usize = 2048;
    const HOP: usize = 512;
    let bins = N / 2;
    let mut power = vec![0.0_f32; bins];
    let mut tail_power = vec![0.0_f32; bins];
    let mut fft_buf = vec![(0.0_f32, 0.0_f32); N];
    let mut windows = 0usize;
    let mut tail_windows = 0usize;

    for w in 0..4 {
        let start = onset + w * HOP;
        if w > 0 && start >= mono.len() {
            break;
        }
        windows += 1;
        for (i, slot) in fft_buf.iter_mut().enumerate().take(N) {
            let s = mono.get(start + i).copied().unwrap_or(0.0);
            let hann = 0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / (N - 1) as f32).cos());
            *slot = (s * hann, 0.0);
        }
        crate::fft32::fft_radix2_inplace(&mut fft_buf);
        for (bin, &(re, im)) in fft_buf[..bins].iter().enumerate() {
            let p = re * re + im * im;
            power[bin] += p;
            if w >= 2 {
                tail_power[bin] += p;
            }
        }
        if w >= 2 {
            tail_windows += 1;
        }
    }
    if windows > 1 {
        let inv = 1.0 / windows as f32;
        for p in &mut power {
            *p *= inv;
        }
    }

    let hz_per_bin = sample_rate / N as f32;
    let (mut sub_e, mut low_mid_e, mut mid_e, mut high_mid_e, mut high_e) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
    let (mut total_e, mut weighted_freq) = (0.0_f32, 0.0_f32);
    let (mut peak_bin_e, mut peak_hz) = (0.0_f32, 120.0_f32);
    let (mut flat_sum_log, mut flat_sum, mut flat_count) = (0.0_f64, 0.0_f64, 0usize);
    let (mut tail_total_e, mut tail_wire_e) = (0.0_f32, 0.0_f32);

    for (bin, &p) in power.iter().enumerate() {
        let hz = bin as f32 * hz_per_bin;
        if !(20.0..=20000.0).contains(&hz) {
            continue;
        }
        total_e += p;
        weighted_freq += hz * p;
        if tail_windows > 0 {
            let tp = tail_power[bin];
            tail_total_e += tp;
            if hz >= 1200.0 {
                tail_wire_e += tp;
            }
        }
        if (20.0..92.0).contains(&hz) {
            sub_e += p;
        } else if (92.0..400.0).contains(&hz) {
            low_mid_e += p;
        } else if (400.0..2000.0).contains(&hz) {
            mid_e += p;
        } else if (2000.0..6000.0).contains(&hz) {
            high_mid_e += p;
        } else {
            high_e += p;
        }
        if (40.0..=1000.0).contains(&hz) && p > peak_bin_e {
            peak_bin_e = p;
            peak_hz = hz;
        }
        if (500.0..=12000.0).contains(&hz) {
            let p64 = f64::from(p) + 1.0e-12;
            flat_sum_log += p64.ln();
            flat_sum += p64;
            flat_count += 1;
        }
    }

    if total_e <= 1.0e-12 {
        return None;
    }

    let flatness = if flat_count > 0 && flat_sum > 0.0 {
        let geo = (flat_sum_log / flat_count as f64).exp();
        let arith = flat_sum / flat_count as f64;
        (geo / arith) as f32
    } else {
        0.0
    };
    let tail_wire = if tail_total_e > 1.0e-12 { tail_wire_e / tail_total_e } else { (high_mid_e + high_e) / total_e };

    Some(AcousticFeatures {
        decay_ms,
        sub_low: sub_e / total_e,
        low_mid: low_mid_e / total_e,
        mid: mid_e / total_e,
        high_mid: high_mid_e / total_e,
        high: high_e / total_e,
        centroid_hz: weighted_freq / total_e,
        peak_hz,
        flatness,
        zcr,
        clap_peaks,
        crest_factor,
        tail_wire,
        tail_zcr,
    })
}

pub fn classify_audio(f: AcousticFeatures) -> ClassifiedRole {
    let snare_wire = f.high_mid + f.high;
    let body = f.sub_low + f.low_mid;

    // Sustained broadband snare-wire noise persisting into the tail (>= 23 ms) separates fat,
    // low-tuned, or sub-layered snares from punchy/clicky kicks (whose beater click ends < 12 ms)
    // and from tonal percussion like woodblocks/cowbells (whose spectral flatness is near zero).
    let sustained_wire = f.flatness >= 0.04
        && (f.tail_wire >= 0.12 || (snare_wire >= 0.14 && f.tail_wire >= 0.08) || (f.mid + snare_wire >= 0.30 && f.tail_wire >= 0.06 && f.tail_zcr >= 0.032));

    // A bare drum shell: no wires, no metal. Toms ring longer than kicks and above a kick's pitch.
    let bare_shell = snare_wire < 0.02 && f.tail_wire < 0.02 && f.tail_zcr < 0.03;
    // A floor tom can be tuned as low as a kick. Even in a clipped attack the shell
    // has a steady, full envelope; a kick generally has a much sharper initial peak.
    let clipped_shell = f.decay_ms <= 55.0 && f.crest_factor < 2.5 && f.low_mid > 0.12;
    if bare_shell && f.peak_hz >= 60.0 && (f.decay_ms >= 290.0 || clipped_shell) {
        return ClassifiedRole::GenericTom { pitch_hz: f.peak_hz };
    }

    // A short electronic kick sweeps down from a high attack into a very clean sine.
    if bare_shell && f.peak_hz < 150.0 && f.decay_ms < 280.0 && f.zcr > 2.0 * f.tail_zcr && f.zcr > 0.025 && f.tail_wire < 0.002 {
        return ClassifiedRole::Fixed(DrumRole::Kick);
    }

    let strong_sub_kick = f.sub_low >= 0.42 && !sustained_wire && !(f.sub_low < 0.60 && f.centroid_hz >= 900.0 && snare_wire >= 0.10);
    let low_body_kick = body >= 0.65 && f.centroid_hz < 500.0 && f.peak_hz < 95.0 && snare_wire < 0.14 && !sustained_wire && f.tail_zcr < 0.032;
    if strong_sub_kick || low_body_kick {
        return ClassifiedRole::Fixed(DrumRole::Kick);
    }

    let clean_tone = bare_shell || (f.flatness < 0.05 && snare_wire < 0.05 && f.tail_wire < 0.06);
    if (f.low_mid >= 0.30 || (body >= 0.50 && (75.0..=420.0).contains(&f.peak_hz))) && clean_tone {
        return ClassifiedRole::GenericTom { pitch_hz: f.peak_hz };
    }

    // Metal has almost no drum shell in it. A cymbal recorded in a room can have some, but it rings
    // longer than a snare, and a pedal hat is a short hiss with a thump.
    let metal = body < 0.08 && (snare_wire >= 0.45 || f.centroid_hz >= 3800.0);
    let ringing = f.decay_ms >= 550.0 && f.tail_wire >= 0.5;
    let pedal_hat = f.high >= 0.35 && f.zcr >= 0.25 && f.decay_ms < 140.0;
    if metal || ringing || pedal_hat {
        // A foot closing the hats leaves a low thump underneath the hiss.
        if pedal_hat && body > 0.12 || (f.high > 0.5 && body > 0.025 && f.peak_hz < 230.0 && f.clap_peaks == 1) {
            return ClassifiedRole::Fixed(DrumRole::PedalHat);
        }
        // A truncated wash still has broad midrange energy. Do not treat the file end
        // as a quick close when the initial attack is nearly as loud as the body.
        let cut = f.decay_ms <= 55.0 && f.crest_factor < 5.0;
        if f.clap_peaks >= 2 && f.mid >= 0.25 && f.high < 0.40 && f.decay_ms < 320.0 && !cut {
            return ClassifiedRole::Fixed(DrumRole::Clap);
        }
        if f.decay_ms < 190.0 && !(cut && f.centroid_hz < 8000.0) {
            return ClassifiedRole::Fixed(DrumRole::ClosedHat);
        }
        // A ride has a distinct stick attack over a sustained ring, or a narrow bell tone.
        if f.centroid_hz < 12_500.0 && (f.flatness < 0.20 || (f.clap_peaks <= 1 && f.crest_factor >= 8.0)) {
            return ClassifiedRole::Fixed(DrumRole::Ride);
        }
        // Small cymbals bloom brightly but die away sooner than a large crash.
        if f.decay_ms < 500.0 && f.high > 0.55 && f.low_mid < 0.01 && f.peak_hz > 600.0 && f.centroid_hz < 12_500.0 {
            return ClassifiedRole::Fixed(DrumRole::Splash);
        }
        if f.decay_ms < 280.0 && f.high > 0.75 {
            return ClassifiedRole::Fixed(DrumRole::ClosedHat);
        }
        let open_hat = if f.centroid_hz < 12_500.0 { f.centroid_hz >= 7200.0 && f.flatness >= 0.32 } else { f.decay_ms < 520.0 };
        if open_hat {
            return ClassifiedRole::Fixed(DrumRole::OpenHat);
        }
        // A china has a noisy, mid-heavy wash with a higher resonance than most crashes.
        if (f.peak_hz > 900.0 && f.mid > 0.10 && f.low_mid < 0.02 && f.high < 0.45) || (f.decay_ms < 500.0 && f.flatness > 0.5 && f.high_mid > 0.4) {
            return ClassifiedRole::Fixed(DrumRole::China);
        }
        return ClassifiedRole::Fixed(DrumRole::Crash);
    }
    if body < 0.20 && f.mid >= 0.30 && f.tail_wire >= 0.75 && f.decay_ms < 320.0 {
        return ClassifiedRole::Fixed(DrumRole::Clap);
    }

    if sustained_wire
        || (f.sub_low < 0.52
            && (f.mid + f.high_mid >= 0.28
                || (f.low_mid >= 0.08
                    && (snare_wire >= 0.04 || (f.flatness >= 0.04 && f.tail_wire >= 0.07) || (f.flatness >= 0.05 && f.mid + snare_wire >= 0.12)))))
    {
        if body < 0.14 && f.clap_peaks >= 2 && f.centroid_hz > 1100.0 && f.decay_ms < 320.0 {
            return ClassifiedRole::Fixed(DrumRole::Clap);
        }
        if sustained_wire
            || f.flatness >= 0.05
            || f.zcr >= 0.045
            || (body >= 0.12 && f.tail_zcr >= 0.032)
            || (f.low_mid >= 0.08 && snare_wire >= 0.04)
            || (f.mid + f.high_mid >= 0.45 && (snare_wire >= 0.15 || f.flatness >= 0.06) && (40.0..=550.0).contains(&f.decay_ms))
        {
            return ClassifiedRole::Fixed(DrumRole::Snare);
        }
        return ClassifiedRole::Fixed(DrumRole::Perc);
    }

    if f.peak_hz < 105.0 && f.centroid_hz < 450.0 && f.tail_zcr < 0.03 && snare_wire < 0.08 {
        ClassifiedRole::Fixed(DrumRole::Kick)
    } else if f.centroid_hz >= 3500.0 {
        ClassifiedRole::Fixed(DrumRole::ClosedHat)
    } else if f.low_mid + f.mid >= 0.30 && (f.flatness >= 0.045 || (f.low_mid >= 0.15 && f.tail_wire >= 0.08 && f.tail_zcr >= 0.032)) {
        ClassifiedRole::Fixed(DrumRole::Snare)
    } else {
        ClassifiedRole::Fixed(DrumRole::Perc)
    }
}

pub fn classify_sample_tag(filename: &str, features: Option<AcousticFeatures>) -> &'static str {
    sample_tag(None, filename, features)
}

pub fn sample_tag(title: Option<&str>, filename: &str, features: Option<AcousticFeatures>) -> &'static str {
    let role = title.and_then(title_hint).or_else(|| hint_for_name(filename, features.is_some())).or_else(|| features.map(classify_audio));
    match role {
        Some(ClassifiedRole::Fixed(DrumRole::Kick)) => "Kick",
        Some(ClassifiedRole::Fixed(DrumRole::Snare | DrumRole::Rim)) => "Snare",
        Some(ClassifiedRole::Fixed(DrumRole::Clap)) => "Clap",
        Some(ClassifiedRole::Fixed(DrumRole::ClosedHat | DrumRole::OpenHat | DrumRole::PedalHat)) => "Hat",
        Some(ClassifiedRole::Fixed(DrumRole::HighTom | DrumRole::MidTom | DrumRole::FloorTom) | ClassifiedRole::GenericTom { .. }) => "Tom",
        Some(ClassifiedRole::Fixed(DrumRole::Crash | DrumRole::Ride | DrumRole::China | DrumRole::Splash)) => "Cymbal",
        Some(ClassifiedRole::Fixed(DrumRole::Perc)) => "Perc",
        None => "Other",
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-sample-analysis/unit/drum_classify.rs"]
mod tests;
