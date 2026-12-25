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

pub(crate) fn sample_tag(title: Option<&str>, filename: &str, features: Option<AcousticFeatures>) -> &'static str {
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
mod tests {
    use super::*;

    /// Numbers measured from real kit sounds; the old rules got every sound marked `*` wrong.
    #[test]
    #[rustfmt::skip]
    fn real_kit_sounds_get_their_own_drum() {
        type Row = (&'static str, &'static str, [f32; 14]);
        const SOUNDS: [Row; 21] = [
            ("kick", "Kick", [49.89, 0.9043, 0.09097, 0.004261, 0.0004381, 0.0000642, 70.63, 64.6, 0.1089, 0.008163, 3.0, 2.772, 0.001763, 0.008775]),
            ("clicky kick", "Kick", [94.78, 0.9293, 0.04838, 0.005868, 0.014, 0.002489, 134.8, 43.07, 0.3241, 0.02086, 4.0, 2.447, 0.007984, 0.01974]),
            ("rim shot", "Snare", [59.86, 0.001375, 0.1064, 0.7096, 0.1553, 0.02727, 1516.0, 387.6, 0.1324, 0.09252, 1.0, 9.458, 0.6502, 0.1141]),
            ("ringing snare", "Snare", [349.2, 0.03376, 0.3331, 0.4223, 0.1669, 0.04398, 1385.0, 387.6, 0.2521, 0.08662, 2.0, 3.834, 0.3155, 0.1024]),
            ("bright snare", "Snare", [199.5, 0.001519, 0.3947, 0.05869, 0.2665, 0.2786, 3600.0, 236.9, 0.6894, 0.1578, 1.0, 5.486, 0.7941, 0.234]),
            ("high tom*", "Tom", [498.9, 0.0004157, 0.9588, 0.03753, 0.002809, 0.0004459, 201.0, 172.3, 0.1026, 0.01224, 1.0, 2.56, 0.003275, 0.008775]),
            ("low tom*", "Tom", [354.2, 0.4042, 0.5725, 0.01582, 0.006251, 0.00129, 149.8, 129.2, 0.2792, 0.03129, 4.0, 2.663, 0.006322, 0.02303]),
            ("noisy floor tom*", "Tom", [868.0, 0.0009645, 0.9895, 0.004991, 0.002842, 0.001659, 163.3, 129.2, 0.4321, 0.01542, 1.0, 3.691, 0.002982, 0.008775]),
            ("deep tom*", "Tom", [299.3, 0.8401, 0.1564, 0.002486, 0.0008425, 0.0001847, 95.43, 86.13, 0.1654, 0.02041, 6.0, 3.463, 0.001306, 0.004388]),
            ("clap*", "Clap", [54.88, 0.0002769, 0.1709, 0.4061, 0.3378, 0.08493, 2421.0, 215.3, 0.3044, 0.1651, 1.0, 11.36, 0.9057, 0.2026]),
            ("low clap*", "Clap", [74.83, 0.0003207, 0.09323, 0.3592, 0.3267, 0.2205, 3698.0, 236.9, 0.5233, 0.1868, 1.0, 6.812, 0.7858, 0.245]),
            ("closed hat", "Hat", [174.6, 0.0001473, 0.004732, 0.02287, 0.1843, 0.7879, 9393.0, 430.7, 0.4434, 0.4263, 2.0, 6.351, 0.9829, 0.449]),
            ("open hat*", "Hat", [628.6, 0.00008185, 0.007301, 0.04518, 0.2189, 0.7285, 8531.0, 409.1, 0.4233, 0.4127, 3.0, 5.316, 0.9646, 0.3938]),
            ("washy open hat*", "Hat", [848.1, 0.00006666, 0.01687, 0.1399, 0.2815, 0.5616, 7347.0, 516.8, 0.5035, 0.3392, 3.0, 4.516, 0.8893, 0.3697]),
            ("pedal hat*", "Hat", [104.8, 0.01789, 0.4488, 0.02624, 0.1189, 0.3881, 4932.0, 258.4, 0.5319, 0.2866, 1.0, 7.879, 0.4574, 0.3097]),
            ("crash", "Cymbal", [893.0, 0.00009945, 0.06129, 0.2276, 0.5466, 0.1645, 3800.0, 430.7, 0.355, 0.1968, 2.0, 4.359, 0.8459, 0.2135]),
            ("roomy crash*", "Cymbal", [1412.0, 0.0002038, 0.4164, 0.2453, 0.2805, 0.0576, 1903.0, 387.6, 0.2329, 0.1306, 2.0, 4.187, 0.5348, 0.136]),
            ("dark crash*", "Cymbal", [1177.0, 0.0006673, 0.1186, 0.4675, 0.3397, 0.07351, 2108.0, 409.1, 0.3005, 0.1628, 3.0, 4.712, 0.5479, 0.1444]),
            ("short china*", "Cymbal", [364.2, 0.00002552, 0.004351, 0.05374, 0.5266, 0.4153, 5796.0, 495.3, 0.5699, 0.2658, 2.0, 5.074, 0.9746, 0.2808]),
            ("ride bow", "Cymbal", [798.2, 0.00002317, 0.04402, 0.04652, 0.1239, 0.7856, 9227.0, 301.5, 0.2948, 0.458, 1.0, 8.633, 0.9251, 0.3993]),
            ("ride bell", "Cymbal", [738.3, 0.00001505, 0.04519, 0.07366, 0.6475, 0.2336, 4967.0, 215.3, 0.2562, 0.2776, 1.0, 14.54, 0.925, 0.2537]),
        ];
        for (name, drum, v) in SOUNDS {
            let features = AcousticFeatures {
                decay_ms: v[0], sub_low: v[1], low_mid: v[2], mid: v[3], high_mid: v[4], high: v[5], centroid_hz: v[6],
                peak_hz: v[7], flatness: v[8], zcr: v[9], clap_peaks: v[10] as usize, crest_factor: v[11], tail_wire: v[12], tail_zcr: v[13],
            };
            assert_eq!(classify_sample_tag("x", Some(features)), drum, "{name}");
        }
    }

    #[test]
    #[rustfmt::skip]
    fn acoustic_rules_recognize_kit_articulations() {
        type Row = (&'static str, &'static str, [f32; 14]);
        const SOUNDS: [Row; 8] = [
            ("electronic kick*", "Kick", [164.6, 0.06448, 0.9238, 0.008363, 0.002117, 0.001284, 161.6, 129.2, 0.2728, 0.03991, 4.0, 2.073, 0.001163, 0.009506]),
            ("low ringing floor tom*", "Tom", [987.8, 0.9359, 0.06014, 0.002319, 0.001462, 0.0001857, 86.0, 64.6, 0.1681, 0.01678, 7.0, 2.742, 0.001149, 0.004753]),
            ("cut floor tom*", "Tom", [39.91, 0.8269, 0.1701, 0.001958, 0.0008961, 0.0001888, 92.67, 86.13, 0.1812, 0.01333, 7.0, 1.86, 0.001154, 0.003615]),
            ("open hat*", "OpenHat", [424.0, 0.00149, 0.004245, 0.2081, 0.1297, 0.6565, 8350.0, 495.3, 0.3567, 0.39274377, 2.0, 5.417, 0.948, 0.4099]),
            ("pedal chick", "PedalHat", [49.89, 0.009611, 0.2627, 0.09313, 0.1674, 0.4671, 6548.0, 301.5, 0.6357, 0.3389, 1.0, 4.682, 0.4294, 0.3438]),
            ("ride cup*", "Ride", [528.8, 0.0001132, 0.0332, 0.1178, 0.5738, 0.2751, 5098.0, 538.3, 0.182, 0.2803, 1.0, 6.519, 0.8934, 0.2377]),
            ("splash*", "Splash", [394.1, 0.0005337, 0.0003811, 0.1675, 0.1471, 0.6845, 6330.0, 947.5, 0.4054, 0.2571, 3.0, 4.857, 0.935, 0.309]),
            ("china*", "China", [848.1, 2.287e-05, 0.003333, 0.2151, 0.6141, 0.1674, 3854.0, 990.5, 0.3072, 0.1873, 2.0, 3.825, 0.9659, 0.1945]),
        ];
        for (name, drum, v) in SOUNDS {
            let features = AcousticFeatures {
                decay_ms: v[0], sub_low: v[1], low_mid: v[2], mid: v[3], high_mid: v[4], high: v[5], centroid_hz: v[6],
                peak_hz: v[7], flatness: v[8], zcr: v[9], clap_peaks: v[10] as usize, crest_factor: v[11], tail_wire: v[12], tail_zcr: v[13],
            };
            let actual = match classify_audio(features) {
                ClassifiedRole::Fixed(role) => role.label().replace(' ', ""),
                ClassifiedRole::GenericTom { .. } => "Tom".to_owned(),
            };
            assert_eq!(actual, drum, "{name}");
        }
    }

    #[test]
    fn kit_names_identify_articulations() {
        for name in ["opening_01.wav", "that_chord.wav"] {
            assert!(name_hint(name).is_none(), "{name}");
        }
        for (name, label) in [
            ("Rack Tom 2", "Mid Tom"),
            ("T1-01.wav", "High Tom"),
            ("HHOpen.wav", "Open Hat"),
            ("HHClose.wav", "Closed Hat"),
            ("RideCup.wav", "Ride"),
            ("China", "China"),
            ("Splash", "Splash"),
            ("Hats Pedal Chick", "Pedal Hat"),
            ("Side Stick", "Side Stick"),
        ] {
            let Some(ClassifiedRole::Fixed(role)) = name_hint(name) else { panic!("{name}") };
            assert_eq!(role.label(), label, "{name}");
        }
    }

    #[test]
    fn media_keeps_osu_claps_only_when_audio_is_unavailable() {
        let clip = AudioClip { samples: (0..4410).map(|i| (i as f32 * 0.008).sin()).collect(), sample_rate: 44100, channels: 1 };
        assert_eq!(classify_sample_tag("soft-hitclap.wav", None), "Clap");
        assert_eq!(classify_sample_tag("soft-hitclap.wav", extract_features(&clip)), "Kick");
    }

    #[test]
    fn unknown_titles_fall_through_to_the_filename() {
        assert_eq!(sample_tag(Some("Hats Pedal Chick"), "kick.wav", None), "Hat");
        assert_eq!(sample_tag(Some("Take 1"), "kick.wav", None), "Kick");
        assert_eq!(sample_tag(None, "soft-hitclap2.wav", None), "Clap");
        assert_eq!(sample_tag(None, "custom.wav", None), "Other");
    }

    #[test]
    fn titles_are_whole_row_names() {
        for (title, tag) in [("Open 1", "Hat"), ("Hi-Hat 1/2 Open", "Hat"), ("14.5\" Snare", "Snare")] {
            assert_eq!(sample_tag(Some(title), "kick.wav", None), tag, "{title}");
        }
    }

    #[test]
    fn only_drum_filenames_give_hints() {
        for name in ["synth_stack", "flame_01", "triangle_C4", "chord_block", "sustainpedal", "cc_01", "t1_piano", "ruff", "wires"] {
            assert!(name_hint(name).is_none(), "{name}");
        }
        for (name, role) in [
            ("rim_shot", DrumRole::Snare),
            ("rim-shot", DrumRole::Snare),
            ("T1-01", DrumRole::HighTom),
            ("Tom Low-Mid", DrumRole::MidTom),
            ("Rack Tom 3", DrumRole::MidTom),
        ] {
            assert!(matches!(name_hint(name), Some(ClassifiedRole::Fixed(r)) if r == role), "{name}");
        }
    }

    #[test]
    fn tom_and_hat_filename_spellings() {
        let label = |hint| match hint {
            Some(ClassifiedRole::Fixed(role)) => role.label(),
            Some(ClassifiedRole::GenericTom { .. }) => "By pitch",
            None => "None",
        };
        for (expected, names) in [
            ("High Tom", &["Hi Tom", "Hi_Tom_01", "Tom Hi", "HTom", "TomHi", "High Tom Low", "Rack Tom 1 Low"][..]),
            ("Floor Tom", &["LowTom", "LoTom", "LTom", "TomLow", "Low Tom", "Tom Low", "Lo Tom"]),
            ("By pitch", &["Toms", "Toms_02", "Tom", "Tom 1"]),
            ("Mid Tom", &["Rack Tom 02", "Rack_Tom_03"]),
            ("Open Hat", &["HH Open", "HH_Open_01", "Open HH", "HH Loose", "HiHat_Loose"]),
            ("Pedal Hat", &["HH Foot", "Foot Hat", "HH_Pedal2", "Pedal1", "HiHat_Foot"]),
            ("None", &["custom", "bottom", "phantom", "atom", "sustainpedal"]),
        ] {
            for name in names {
                assert_eq!(label(name_hint(&format!("{name}.wav"))), expected, "{name}");
                if name.starts_with("Rack") || expected == "Floor Tom" {
                    assert_eq!(label(title_hint(name)), expected, "title {name}");
                }
            }
        }
    }
}
