//! Non-destructive sample editing recipe data types (Phases D1, D2, and D3).

use serde::{Deserialize, Serialize};

/// Curve shape for Fade-In and Fade-Out ramps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FadeCurve {
    Linear,
    Exponential,
    #[default]
    SCurve,
}

impl FadeCurve {
    pub const ALL: [FadeCurve; 3] = [FadeCurve::Linear, FadeCurve::Exponential, FadeCurve::SCurve];

    pub fn label(self) -> &'static str {
        match self {
            FadeCurve::Linear => "Linear",
            FadeCurve::Exponential => "Exp",
            FadeCurve::SCurve => "S-Curve",
        }
    }

    /// Evaluates fade-in gain for normalized progress `t` in `[0.0, 1.0]`.
    pub fn eval(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            FadeCurve::Linear => t,
            FadeCurve::Exponential => t * t,
            FadeCurve::SCurve => 0.5 - 0.5 * (std::f32::consts::PI * t).cos(),
        }
    }
}

/// Output level normalization mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum NormalizeMode {
    #[default]
    Off,
    Peak,
    TruePeakOsuSafe,
}

impl NormalizeMode {
    pub const ALL: [NormalizeMode; 3] = [NormalizeMode::Off, NormalizeMode::Peak, NormalizeMode::TruePeakOsuSafe];

    pub fn label(self) -> &'static str {
        match self {
            NormalizeMode::Off => "Off",
            NormalizeMode::Peak => "Peak",
            NormalizeMode::TruePeakOsuSafe => "True Peak (-0.3 dB)",
        }
    }
}

/// Phase D3 two-sample layering mix controls (Layer A + Layer B).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayerBRecipe {
    pub gain_db: f32,
    pub offset_ms: f32,
    pub invert_polarity: bool,
    pub mute: bool,
    pub solo: bool,
    pub layer_a_mute: bool,
    pub layer_a_solo: bool,
}

impl Default for LayerBRecipe {
    fn default() -> Self {
        Self { gain_db: 0.0, offset_ms: 0.0, invert_polarity: false, mute: false, solo: false, layer_a_mute: false, layer_a_solo: false }
    }
}

impl LayerBRecipe {
    pub fn sanitized(&self) -> Self {
        Self {
            gain_db: clamp_finite(self.gain_db, -24.0, 12.0, 0.0),
            offset_ms: clamp_finite(self.offset_ms, -100.0, 100.0, 0.0),
            invert_polarity: self.invert_polarity,
            mute: self.mute,
            solo: self.solo,
            layer_a_mute: self.layer_a_mute,
            layer_a_solo: self.layer_a_solo,
        }
    }
}

/// Slope for PRE High-Pass and Low-Pass cut filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FilterSlope {
    #[default]
    Slope12,
    Slope24,
}

impl FilterSlope {
    pub const ALL: [FilterSlope; 2] = [FilterSlope::Slope12, FilterSlope::Slope24];

    pub fn label(self) -> &'static str {
        match self {
            FilterSlope::Slope12 => "12 dB",
            FilterSlope::Slope24 => "24 dB",
        }
    }
}

/// Filter shape for a single parametric EQ band.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum EqBandKind {
    #[default]
    Peak,
    LowShelf,
    HighShelf,
    HighPass,
    LowPass,
    Notch,
}

impl EqBandKind {
    pub const ALL: [EqBandKind; 6] =
        [EqBandKind::Peak, EqBandKind::LowShelf, EqBandKind::HighShelf, EqBandKind::HighPass, EqBandKind::LowPass, EqBandKind::Notch];

    pub fn label(self) -> &'static str {
        match self {
            EqBandKind::Peak => "Peak",
            EqBandKind::LowShelf => "Low Shelf",
            EqBandKind::HighShelf => "High Shelf",
            EqBandKind::HighPass => "High Pass",
            EqBandKind::LowPass => "Low Pass",
            EqBandKind::Notch => "Notch",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            EqBandKind::Peak => "Bell",
            EqBandKind::LowShelf => "LS",
            EqBandKind::HighShelf => "HS",
            EqBandKind::HighPass => "HP",
            EqBandKind::LowPass => "LP",
            EqBandKind::Notch => "Notch",
        }
    }

    pub fn uses_gain(self) -> bool {
        matches!(self, EqBandKind::Peak | EqBandKind::LowShelf | EqBandKind::HighShelf)
    }
}

/// Single parametric EQ band.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EqBand {
    pub enabled: bool,
    pub kind: EqBandKind,
    pub freq_hz: f32,
    pub gain_db: f32,
    pub q: f32,
}

impl Default for EqBand {
    fn default() -> Self {
        Self { enabled: true, kind: EqBandKind::Peak, freq_hz: 1_000.0, gain_db: 0.0, q: 0.707 }
    }
}

impl EqBand {
    pub fn sanitized(self) -> Self {
        Self {
            enabled: self.enabled,
            kind: self.kind,
            freq_hz: clamp_finite(self.freq_hz, 20.0, 20_000.0, 1_000.0),
            gain_db: clamp_finite(self.gain_db, -24.0, 24.0, 0.0),
            q: clamp_finite(self.q, 0.1, 16.0, 0.707),
        }
    }
}

/// Default 4-band parametric EQ layout matching Cubase's LO / LMF / HMF / HI bands.
pub fn default_eq_bands() -> [EqBand; 4] {
    [
        EqBand { enabled: true, kind: EqBandKind::LowShelf, freq_hz: 100.0, gain_db: 0.0, q: 0.707 },
        EqBand { enabled: true, kind: EqBandKind::Peak, freq_hz: 500.0, gain_db: 0.0, q: 0.707 },
        EqBand { enabled: true, kind: EqBandKind::Peak, freq_hz: 2_500.0, gain_db: 0.0, q: 0.707 },
        EqBand { enabled: true, kind: EqBandKind::HighShelf, freq_hz: 8_000.0, gain_db: 0.0, q: 0.707 },
    ]
}

fn clamp_finite(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() { value.clamp(min, max) } else { fallback }
}

/// Non-destructive sample editing parameters across Cleanup (D1), Pitch/EQ/Dynamics (D2), and Layering (D3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SampleEditRecipe {
    // Phase D1 — Trim, Cleanup, Fades, Level
    pub trim_start_ms: f32,
    pub trim_end_ms: Option<f32>,
    pub zero_cross_snap: bool,
    pub remove_leading_silence: bool,
    pub reverse: bool,
    pub dc_remove: bool,
    pub fade_in_ms: f32,
    pub fade_in_curve: FadeCurve,
    pub fade_out_ms: f32,
    pub fade_out_curve: FadeCurve,
    pub gain_db: f32,
    pub normalize_mode: NormalizeMode,
    pub normalize_target_db: f32,
    pub safety_limiter: bool,

    // Phase D2 — Pitch & Time Stretch
    pub pitch_semitones: f32,
    pub pitch_cents: f32,
    pub time_stretch: f32,

    // PRE Cut Filters & 4-Band Parametric EQ
    pub pre_hp_enabled: bool,
    pub pre_hp_freq_hz: f32,
    pub pre_hp_slope: FilterSlope,
    pub pre_lp_enabled: bool,
    pub pre_lp_freq_hz: f32,
    pub pre_lp_slope: FilterSlope,
    pub eq_enabled: bool,
    pub eq_bands: [EqBand; 4],

    // Phase D2 — Transient Punch & Compressor
    pub transient_attack: f32,
    pub transient_sustain: f32,
    pub comp_enabled: bool,
    pub comp_threshold_db: f32,
    pub comp_ratio: f32,
    pub comp_attack_ms: f32,
    pub comp_release_ms: f32,
    pub comp_makeup_db: f32,

    // Phase D3 — Two-Sample Layering
    pub layer_b: LayerBRecipe,
}

impl Default for SampleEditRecipe {
    fn default() -> Self {
        Self {
            trim_start_ms: 0.0,
            trim_end_ms: None,
            zero_cross_snap: true,
            remove_leading_silence: false,
            reverse: false,
            dc_remove: false,
            fade_in_ms: 0.0,
            fade_in_curve: FadeCurve::SCurve,
            fade_out_ms: 0.0,
            fade_out_curve: FadeCurve::SCurve,
            gain_db: 0.0,
            normalize_mode: NormalizeMode::Off,
            normalize_target_db: -0.3,
            safety_limiter: true,

            pitch_semitones: 0.0,
            pitch_cents: 0.0,
            time_stretch: 1.0,

            pre_hp_enabled: false,
            pre_hp_freq_hz: 80.0,
            pre_hp_slope: FilterSlope::Slope12,
            pre_lp_enabled: false,
            pre_lp_freq_hz: 16_000.0,
            pre_lp_slope: FilterSlope::Slope12,
            eq_enabled: true,
            eq_bands: default_eq_bands(),

            transient_attack: 0.0,
            transient_sustain: 0.0,
            comp_enabled: false,
            comp_threshold_db: -12.0,
            comp_ratio: 4.0,
            comp_attack_ms: 5.0,
            comp_release_ms: 60.0,
            comp_makeup_db: 0.0,

            layer_b: LayerBRecipe::default(),
        }
    }
}

impl SampleEditRecipe {
    /// Returns a clamped copy with all non-finite or out-of-range parameters bounded safely.
    pub fn sanitized(&self) -> Self {
        Self {
            trim_start_ms: if self.trim_start_ms.is_finite() { self.trim_start_ms.max(0.0) } else { 0.0 },
            trim_end_ms: self.trim_end_ms.filter(|v| v.is_finite() && *v > 0.0),
            zero_cross_snap: self.zero_cross_snap,
            remove_leading_silence: self.remove_leading_silence,
            reverse: self.reverse,
            dc_remove: self.dc_remove,
            fade_in_ms: clamp_finite(self.fade_in_ms, 0.0, 5_000.0, 0.0),
            fade_in_curve: self.fade_in_curve,
            fade_out_ms: clamp_finite(self.fade_out_ms, 0.0, 5_000.0, 0.0),
            fade_out_curve: self.fade_out_curve,
            gain_db: clamp_finite(self.gain_db, -24.0, 24.0, 0.0),
            normalize_mode: self.normalize_mode,
            normalize_target_db: clamp_finite(self.normalize_target_db, -18.0, 0.0, -0.3),
            safety_limiter: self.safety_limiter,

            pitch_semitones: clamp_finite(self.pitch_semitones, -24.0, 24.0, 0.0),
            pitch_cents: clamp_finite(self.pitch_cents, -100.0, 100.0, 0.0),
            time_stretch: clamp_finite(self.time_stretch, 0.25, 4.0, 1.0),

            pre_hp_enabled: self.pre_hp_enabled,
            pre_hp_freq_hz: clamp_finite(self.pre_hp_freq_hz, 20.0, 2_000.0, 80.0),
            pre_hp_slope: self.pre_hp_slope,
            pre_lp_enabled: self.pre_lp_enabled,
            pre_lp_freq_hz: clamp_finite(self.pre_lp_freq_hz, 500.0, 20_000.0, 16_000.0),
            pre_lp_slope: self.pre_lp_slope,
            eq_enabled: self.eq_enabled,
            eq_bands: self.eq_bands.map(EqBand::sanitized),

            transient_attack: clamp_finite(self.transient_attack, -1.0, 1.0, 0.0),
            transient_sustain: clamp_finite(self.transient_sustain, -1.0, 1.0, 0.0),
            comp_enabled: self.comp_enabled,
            comp_threshold_db: clamp_finite(self.comp_threshold_db, -48.0, 0.0, -12.0),
            comp_ratio: clamp_finite(self.comp_ratio, 1.0, 20.0, 4.0),
            comp_attack_ms: clamp_finite(self.comp_attack_ms, 0.5, 100.0, 5.0),
            comp_release_ms: clamp_finite(self.comp_release_ms, 10.0, 500.0, 60.0),
            comp_makeup_db: clamp_finite(self.comp_makeup_db, 0.0, 24.0, 0.0),

            layer_b: self.layer_b.sanitized(),
        }
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
