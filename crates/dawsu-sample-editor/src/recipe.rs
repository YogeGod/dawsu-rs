//! Non-destructive sample editing recipe data types.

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

/// Non-destructive Phase D1 sample editing parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SampleEditRecipe {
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
        }
    }
}

impl SampleEditRecipe {
    /// Returns a clamped copy with all non-finite or out-of-range parameters bounded safely.
    pub fn sanitized(&self) -> Self {
        let trim_start_ms = if self.trim_start_ms.is_finite() { self.trim_start_ms.max(0.0) } else { 0.0 };
        let trim_end_ms = self.trim_end_ms.filter(|v| v.is_finite() && *v > 0.0);
        let fade_in_ms = if self.fade_in_ms.is_finite() { self.fade_in_ms.clamp(0.0, 5_000.0) } else { 0.0 };
        let fade_out_ms = if self.fade_out_ms.is_finite() { self.fade_out_ms.clamp(0.0, 5_000.0) } else { 0.0 };
        let gain_db = if self.gain_db.is_finite() { self.gain_db.clamp(-24.0, 24.0) } else { 0.0 };
        let normalize_target_db = if self.normalize_target_db.is_finite() { self.normalize_target_db.clamp(-18.0, 0.0) } else { -0.3 };
        Self {
            trim_start_ms,
            trim_end_ms,
            zero_cross_snap: self.zero_cross_snap,
            remove_leading_silence: self.remove_leading_silence,
            reverse: self.reverse,
            dc_remove: self.dc_remove,
            fade_in_ms,
            fade_in_curve: self.fade_in_curve,
            fade_out_ms,
            fade_out_curve: self.fade_out_curve,
            gain_db,
            normalize_mode: self.normalize_mode,
            normalize_target_db,
            safety_limiter: self.safety_limiter,
        }
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
