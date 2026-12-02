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
    pub const ALL: [Self; 5] = [
        Self::TopLeft,
        Self::TopCenterLeft,
        Self::TopCenterRight,
        Self::TopRight,
        Self::BottomRight,
    ];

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
            Self::ScaleAroundAbsoluteCenter => {
                "Scale Around Absolute Center (hold Alt: Relative Center)"
            }
            Self::ScaleAroundRelativeCenter => {
                "Scale Around Relative Center (release Alt: Absolute Center)"
            }
        }
    }

    pub const fn uses_scale_factor(self) -> bool {
        matches!(
            self,
            Self::CompressLeft
                | Self::ScaleVertically
                | Self::CompressRight
                | Self::ScaleAroundAbsoluteCenter
                | Self::ScaleAroundRelativeCenter
        )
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
    pub const HITSOUNDS: Self = Self {
        floor: 5,
        max: 100,
        abs_center: 52.5,
        preserve_silent: true,
        respect_subfloor: true,
    };

    pub const KEYSOUNDS: Self = Self {
        floor: 1,
        max: 127,
        abs_center: 64.0,
        preserve_silent: false,
        respect_subfloor: false,
    };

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
        let item_floor = if self.respect_subfloor {
            original.min(self.floor)
        } else {
            self.floor
        };
        candidate
            .round_ties_even()
            .clamp(f64::from(item_floor), f64::from(self.max)) as i32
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
    if count == 0 {
        bounds.abs_center
    } else {
        sum / count as f64
    }
}

/// Normalizes `time` within `[t_min, t_max]` into `[0.0, 1.0]`, returning `0.5` when the span is
/// degenerate (`<= 1e-6`) or non-finite.
pub fn normalized_u(time: f64, t_min: f64, t_max: f64) -> f64 {
    let span = t_max - t_min;
    if !time.is_finite() || !span.is_finite() || span <= 1e-6 {
        0.5
    } else {
        ((time - t_min) / span).clamp(0.0, 1.0)
    }
}

/// Evaluates a single item's transformed value from its original value `original`, normalized
/// horizontal position `u` in `[0.0, 1.0]`, selection `mean`, `mode`, unclamped `delta_v`, and
/// `bounds`.
pub fn transform_value(
    original: i32,
    u: f64,
    mean: f64,
    mode: TransformMode,
    delta_v: f64,
    bounds: ValueBounds,
) -> i32 {
    if !delta_v.is_finite() || delta_v == 0.0 {
        return bounds.clamp_item(original, f64::from(original));
    }
    let u = if u.is_finite() {
        u.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let v = f64::from(original);
    let m = if mean.is_finite() {
        mean
    } else {
        bounds.abs_center
    };
    let f = bounds.scale_factor(delta_v);
    let candidate = match mode {
        TransformMode::TiltLeft => v + delta_v * (1.0 - u),
        TransformMode::CompressLeft => m + (v - m) * (1.0 + (f - 1.0) * (1.0 - u)),
        TransformMode::ScaleVertically => v * f,
        TransformMode::MoveVertically => v + delta_v,
        TransformMode::CompressRight => m + (v - m) * (1.0 + (f - 1.0) * u),
        TransformMode::TiltRight => v + delta_v * u,
        TransformMode::ScaleAroundAbsoluteCenter => {
            bounds.abs_center + (v - bounds.abs_center) * f
        }
        TransformMode::ScaleAroundRelativeCenter => m + (v - m) * f,
    };
    bounds.clamp_item(original, candidate)
}

/// Transforms a slice of `(time_ms, original_value)` items in one pass using their shared time span
/// and mean (or an explicit `mean_override` when aligning multi-hit moments).
pub fn apply_transform(
    items: &[(f64, i32)],
    mode: TransformMode,
    delta_v: f64,
    bounds: ValueBounds,
    mean_override: Option<f64>,
) -> Vec<i32> {
    if items.is_empty() {
        return Vec::new();
    }
    let mut t_min = f64::INFINITY;
    let mut t_max = f64::NEG_INFINITY;
    for &(t, _) in items {
        if t.is_finite() {
            t_min = t_min.min(t);
            t_max = t_max.max(t);
        }
    }
    let mean = mean_override.unwrap_or_else(|| {
        selection_mean(items.iter().map(|&(_, v)| v), bounds)
    });
    items
        .iter()
        .map(|&(t, v)| {
            let u = normalized_u(t, t_min, t_max);
            transform_value(v, u, mean, mode, delta_v, bounds)
        })
        .collect()
}

/// Formats the floating HUD readout shown while dragging a handle.
pub fn hud_readout(mode: TransformMode, delta_v: f64, bounds: ValueBounds, suffix: &str) -> String {
    let label = mode.short_label();
    if mode.uses_scale_factor() {
        let f = bounds.scale_factor(delta_v);
        format!("{label}  ×{f:.2}")
    } else {
        let d = if delta_v.is_finite() {
            delta_v.round_ties_even() as i32
        } else {
            0
        };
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
mod tests {
    use super::*;

    #[test]
    fn handle_slot_alt_pairing_matches_cubase_layout() {
        assert_eq!(HandleSlot::TopLeft.mode(false), TransformMode::TiltLeft);
        assert_eq!(HandleSlot::TopLeft.mode(true), TransformMode::CompressLeft);
        assert_eq!(
            HandleSlot::TopCenterLeft.mode(false),
            TransformMode::ScaleVertically
        );
        assert_eq!(
            HandleSlot::TopCenterLeft.mode(true),
            TransformMode::ScaleVertically
        );
        assert_eq!(
            HandleSlot::TopCenterRight.mode(false),
            TransformMode::MoveVertically
        );
        assert_eq!(HandleSlot::TopRight.mode(false), TransformMode::TiltRight);
        assert_eq!(
            HandleSlot::TopRight.mode(true),
            TransformMode::CompressRight
        );
        assert_eq!(
            HandleSlot::BottomRight.mode(false),
            TransformMode::ScaleAroundAbsoluteCenter
        );
        assert_eq!(
            HandleSlot::BottomRight.mode(true),
            TransformMode::ScaleAroundRelativeCenter
        );
    }

    #[test]
    fn tilt_left_and_tilt_right_anchor_opposite_ends() {
        let items = [(0.0, 60), (500.0, 60), (1000.0, 60)];
        let left_up = apply_transform(&items, TransformMode::TiltLeft, 20.0, ValueBounds::HITSOUNDS, None);
        assert_eq!(left_up, vec![80, 70, 60]);

        let right_down = apply_transform(&items, TransformMode::TiltRight, -20.0, ValueBounds::HITSOUNDS, None);
        assert_eq!(right_down, vec![60, 50, 40]);
    }

    #[test]
    fn compress_left_and_right_weight_dynamics_around_mean() {
        // Mean = 60. Dragging down by half range (-47.5) -> scale_factor = 0.0 (flat at anchor side).
        let items = [(0.0, 80), (500.0, 40), (1000.0, 60)];
        let comp_l = apply_transform(
            &items,
            TransformMode::CompressLeft,
            -47.5,
            ValueBounds::HITSOUNDS,
            None,
        );
        // u=0 -> weight 1.0 -> collapses to mean 60; u=0.5 -> weight 0.5 -> halfway (50); u=1.0 -> unchanged (60).
        assert_eq!(comp_l, vec![60, 50, 60]);

        let items2 = [(0.0, 60), (500.0, 40), (1000.0, 80)];
        let comp_r = apply_transform(
            &items2,
            TransformMode::CompressRight,
            -47.5,
            ValueBounds::HITSOUNDS,
            None,
        );
        assert_eq!(comp_r, vec![60, 50, 60]);
    }

    #[test]
    fn scale_vertically_move_vertically_and_center_modes_match_spec() {
        let items = [(0.0, 40), (1000.0, 80)];
        // Move +15
        assert_eq!(
            apply_transform(&items, TransformMode::MoveVertically, 15.0, ValueBounds::HITSOUNDS, None),
            vec![55, 95]
        );
        // Scale vertically by +half_range -> f = 2.0 -> 80, 100 (clamped)
        assert_eq!(
            apply_transform(&items, TransformMode::ScaleVertically, 47.5, ValueBounds::HITSOUNDS, None),
            vec![80, 100]
        );
        // Relative center (mean = 60): f = 0.0 -> both collapse to 60
        assert_eq!(
            apply_transform(
                &items,
                TransformMode::ScaleAroundRelativeCenter,
                -47.5,
                ValueBounds::HITSOUNDS,
                None
            ),
            vec![60, 60]
        );
        // Absolute center (52.5): f = 0.0 -> both collapse to 52 (round_ties_even of 52.5 = 52)
        assert_eq!(
            apply_transform(
                &items,
                TransformMode::ScaleAroundAbsoluteCenter,
                -47.5,
                ValueBounds::HITSOUNDS,
                None
            ),
            vec![52, 52]
        );
    }

    #[test]
    fn preserves_silent_zero_and_r15_subfloor_and_handles_edge_cases() {
        // Silent 0% stays 0%; 3% sub-floor never pushed below 3%; normal 50% floors at 5%.
        let items = [(1000.0, 0), (1000.0, 3), (1000.0, 50)];
        // Equal timestamps (span == 0) -> u = 0.5, no NaN/panic.
        let down = apply_transform(&items, TransformMode::MoveVertically, -80.0, ValueBounds::HITSOUNDS, None);
        assert_eq!(down, vec![0, 3, 5]);

        // NaN and Inf delta_v keep original values intact.
        assert_eq!(
            apply_transform(&items, TransformMode::TiltLeft, f64::NAN, ValueBounds::HITSOUNDS, None),
            vec![0, 3, 50]
        );
        assert_eq!(
            apply_transform(&items, TransformMode::ScaleVertically, f64::INFINITY, ValueBounds::HITSOUNDS, None),
            vec![0, 3, 50]
        );

        // Keysounds bounds clamp cleanly to 1..=127 around abs_center 64.
        let ks_items = [(0.0, 20), (500.0, 120)];
        assert_eq!(
            apply_transform(&ks_items, TransformMode::MoveVertically, 30.0, ValueBounds::KEYSOUNDS, None),
            vec![50, 127]
        );
        assert_eq!(
            apply_transform(&ks_items, TransformMode::MoveVertically, -40.0, ValueBounds::KEYSOUNDS, None),
            vec![1, 80]
        );
        assert_eq!(
            apply_transform(
                &ks_items,
                TransformMode::ScaleAroundAbsoluteCenter,
                -63.0,
                ValueBounds::KEYSOUNDS,
                None
            ),
            vec![64, 64]
        );
    }

    #[test]
    fn hud_readout_formats_deltas_and_multipliers() {
        assert_eq!(
            hud_readout(TransformMode::TiltLeft, -26.0, ValueBounds::HITSOUNDS, "%"),
            "Tilt Left  −26%"
        );
        assert_eq!(
            hud_readout(TransformMode::MoveVertically, 12.0, ValueBounds::KEYSOUNDS, ""),
            "Move  +12"
        );
        assert_eq!(
            hud_readout(TransformMode::ScaleAroundRelativeCenter, 0.0, ValueBounds::HITSOUNDS, "%"),
            "Rel Center  ×1.00"
        );
    }
}
