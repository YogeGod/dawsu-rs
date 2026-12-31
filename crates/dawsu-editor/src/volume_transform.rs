//! Pure Cubase-style vertical volume/velocity selection transform engine.
//!
//! Shared by both the Hitsounds Volume lane (`5..=100%`, R15 sub-floor and silent `0%`
//! preservation) and the Keysounds Velocity lane (`1..=127` MIDI velocity).
//! Zero UI or application dependencies.

/// The 5 physical handle slots drawn around a multi-bar selection box.
/// Keying UI widgets by `HandleSlot` (not `TransformMode`) preserves active pointer drags
/// when `Alt` is toggled mid-drag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HandleSlot {
    TopLeft,
    TopCenterLeft,
    TopCenterRight,
    TopRight,
    BottomRight,
}

impl HandleSlot {
    pub const ALL: [Self; 5] = [Self::TopLeft, Self::TopCenterLeft, Self::TopCenterRight, Self::TopRight, Self::BottomRight];

    /// Resolves the active Cubase transform mode for this handle slot given whether `Alt` is held.
    pub const fn mode(self, alt: bool) -> TransformMode {
        match (self, alt) {
            (Self::TopLeft, false) => TransformMode::TiltLeft,
            (Self::TopLeft, true) => TransformMode::CompressLeft,
            (Self::TopCenterLeft, _) => TransformMode::ScaleVertically,
            (Self::TopCenterRight, _) => TransformMode::MoveVertically,
            (Self::TopRight, false) => TransformMode::TiltRight,
            (Self::TopRight, true) => TransformMode::CompressRight,
            (Self::BottomRight, false) => TransformMode::ScaleAroundAbsoluteCenter,
            (Self::BottomRight, true) => TransformMode::ScaleAroundRelativeCenter,
        }
    }

    /// True if holding `Alt` switches this handle slot to a secondary paired mode.
    pub const fn has_alt_mode(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight | Self::BottomRight)
    }
}

/// The 8 vertical Cubase Pro 16 Controller Display transform modes (excluding horizontal Stretch).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransformMode {
    /// Handle 1 (TL): right endpoint fixed, left moves by `delta_v`.
    TiltLeft,
    /// Handle 2 (Alt + TL): compress/expand around selection mean weighted linearly to the left.
    CompressLeft,
    /// Handle 3 (Top-Center-Left): multiplicative vertical scale from 0.
    ScaleVertically,
    /// Handle 4 (Top-Center-Right & upper border): uniform vertical offset.
    MoveVertically,
    /// Handle 5 (Alt + TR): compress/expand around selection mean weighted linearly to the right.
    CompressRight,
    /// Handle 6 (TR): left endpoint fixed, right moves by `delta_v`.
    TiltRight,
    /// Handle 8 (BR): expand/compress dynamics around the fixed lane midpoint (`abs_center`).
    ScaleAroundAbsoluteCenter,
    /// Handle 9 (Alt + BR): expand/compress dynamics around the selection's mean.
    ScaleAroundRelativeCenter,
}

impl TransformMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::TiltLeft => "Tilt Left",
            Self::CompressLeft => "Compress Left",
            Self::ScaleVertically => "Scale Vertically",
            Self::MoveVertically => "Move Vertically",
            Self::CompressRight => "Compress Right",
            Self::TiltRight => "Tilt Right",
            Self::ScaleAroundAbsoluteCenter => "Scale Around Absolute Center",
            Self::ScaleAroundRelativeCenter => "Scale Around Relative Center",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::TiltLeft => "Tilt Left",
            Self::CompressLeft => "Compress L",
            Self::ScaleVertically => "Scale V",
            Self::MoveVertically => "Move",
            Self::CompressRight => "Compress R",
            Self::TiltRight => "Tilt Right",
            Self::ScaleAroundAbsoluteCenter => "Abs Center",
            Self::ScaleAroundRelativeCenter => "Rel Center",
        }
    }

    pub const fn undo_label(self) -> &'static str {
        match self {
            Self::TiltLeft => "Tilt volumes left",
            Self::CompressLeft => "Compress volumes left",
            Self::ScaleVertically => "Scale volumes",
            Self::MoveVertically => "Move volumes",
            Self::CompressRight => "Compress volumes right",
            Self::TiltRight => "Tilt volumes right",
            Self::ScaleAroundAbsoluteCenter => "Scale volumes around center",
            Self::ScaleAroundRelativeCenter => "Scale volumes around mean",
        }
    }

    pub const fn tooltip(self) -> &'static str {
        match self {
            Self::TiltLeft => "Tilt Left (hold Alt: Compress Left)",
            Self::CompressLeft => "Compress Left (release Alt: Tilt Left)",
            Self::ScaleVertically => "Scale Vertically",
            Self::MoveVertically => "Move Vertically",
            Self::CompressRight => "Compress Right (release Alt: Tilt Right)",
            Self::TiltRight => "Tilt Right (hold Alt: Compress Right)",
            Self::ScaleAroundAbsoluteCenter => "Scale Around Absolute Center (hold Alt: Relative Center)",
            Self::ScaleAroundRelativeCenter => "Scale Around Relative Center (release Alt: Absolute Center)",
        }
    }

    pub const fn uses_scale_factor(self) -> bool {
        matches!(self, Self::CompressLeft | Self::ScaleVertically | Self::CompressRight | Self::ScaleAroundAbsoluteCenter | Self::ScaleAroundRelativeCenter)
    }
}

/// Domain value limits for Hitsounds (`5..=100%`) vs Keysounds (`1..=127`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ValueBounds {
    pub floor: i32,
    pub max: i32,
    pub abs_center: f64,
    /// When true, original `0` values stay `0` (silent sound preservation).
    pub preserve_silent: bool,
    /// When true, sounds already quieter than `floor` keep their own value as floor (R15).
    pub respect_subfloor: bool,
}

impl ValueBounds {
    pub const HITSOUNDS: Self = Self { floor: 5, max: 100, abs_center: 52.5, preserve_silent: true, respect_subfloor: true };

    pub const KEYSOUNDS: Self = Self { floor: 1, max: 127, abs_center: 64.0, preserve_silent: false, respect_subfloor: false };

    pub fn range(self) -> f64 {
        f64::from((self.max - self.floor).max(1))
    }

    /// Converts unclamped vertical displacement `delta_v` (in value units) into a smooth scale
    /// factor in `[0.0, 3.0]`: `0` -> `1.0`, `+half_range` -> `2.0`, `-half_range` -> `0.0`.
    pub fn scale_factor(self, delta_v: f64) -> f64 {
        if !delta_v.is_finite() {
            return 1.0;
        }
        (1.0 + delta_v / (self.range() * 0.5)).clamp(0.0, 3.0)
    }

    fn clamp_item(self, original: i32, candidate: f64) -> i32 {
        if self.preserve_silent && original == 0 {
            return 0;
        }
        if !candidate.is_finite() {
            return original.clamp(0, self.max);
        }
        let item_floor = if self.respect_subfloor { original.min(self.floor) } else { self.floor };
        candidate.round_ties_even().clamp(f64::from(item_floor), f64::from(self.max)) as i32
    }
}

/// Computes the selection mean over non-silent items (or `bounds.abs_center` if none).
pub fn selection_mean(values: impl IntoIterator<Item = i32>, bounds: ValueBounds) -> f64 {
    let mut sum = 0.0;
    let mut count = 0usize;
    for v in values {
        if bounds.preserve_silent && v == 0 {
            continue;
        }
        sum += f64::from(v);
        count += 1;
    }
    if count == 0 { bounds.abs_center } else { sum / count as f64 }
}

/// Normalizes `time` within `[t_min, t_max]` into `[0.0, 1.0]`, returning `0.5` when the span is
/// degenerate (`<= 1e-6`) or non-finite.
pub fn normalized_u(time: f64, t_min: f64, t_max: f64) -> f64 {
    let span = t_max - t_min;
    if !time.is_finite() || !span.is_finite() || span <= 1e-6 { 0.5 } else { ((time - t_min) / span).clamp(0.0, 1.0) }
}

/// Evaluates a single item's transformed value from its original value `original`, normalized
/// horizontal position `u` in `[0.0, 1.0]`, selection `mean`, `mode`, unclamped `delta_v`, and
/// `bounds`.
pub fn transform_value(original: i32, u: f64, mean: f64, mode: TransformMode, delta_v: f64, bounds: ValueBounds) -> i32 {
    if !delta_v.is_finite() || delta_v == 0.0 {
        return bounds.clamp_item(original, f64::from(original));
    }
    let u = if u.is_finite() { u.clamp(0.0, 1.0) } else { 0.5 };
    let v = f64::from(original);
    let m = if mean.is_finite() { mean } else { bounds.abs_center };
    let f = bounds.scale_factor(delta_v);
    let candidate = match mode {
        TransformMode::TiltLeft => v + delta_v * (1.0 - u),
        TransformMode::CompressLeft => m + (v - m) * (1.0 + (f - 1.0) * (1.0 - u)),
        TransformMode::ScaleVertically => v * f,
        TransformMode::MoveVertically => v + delta_v,
        TransformMode::CompressRight => m + (v - m) * (1.0 + (f - 1.0) * u),
        TransformMode::TiltRight => v + delta_v * u,
        TransformMode::ScaleAroundAbsoluteCenter => bounds.abs_center + (v - bounds.abs_center) * f,
        TransformMode::ScaleAroundRelativeCenter => m + (v - m) * f,
    };
    bounds.clamp_item(original, candidate)
}

/// Formats the floating HUD readout shown while dragging a handle.
pub fn hud_readout(mode: TransformMode, delta_v: f64, bounds: ValueBounds, suffix: &str) -> String {
    let label = mode.short_label();
    if mode.uses_scale_factor() {
        let f = bounds.scale_factor(delta_v);
        format!("{label}  ×{f:.2}")
    } else {
        let d = if delta_v.is_finite() { delta_v.round_ties_even() as i32 } else { 0 };
        if d > 0 {
            format!("{label}  +{d}{suffix}")
        } else if d < 0 {
            format!("{label}  −{}{suffix}", d.unsigned_abs())
        } else {
            format!("{label}  0{suffix}")
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-editor/unit/volume_transform.rs"]
mod tests;
