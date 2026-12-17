//! Circles and spinners that hold their own volume (plan P3-05 § 3.2 "Own volume" row, owner
//! decision OD2-A, with § 8.2 m4).
//!
//! osu! plays such an object at its own volume and ignores the green line's. Inside a curve's span
//! the rasterizer writes the curve value into that volume part, adding no green line. The field is
//! rewritten whole as `normal:addition:index:volume:file`, with an explicit normal bank on edited hits, the way
//! compile writes it (`compile.rs:461-470`: field 5 on a circle, field 6 on a spinner).
//!
//! An own volume of 1-5 plays at 5 (`rules::played_volume`) and is never pushed lower (R15), so it
//! is Frozen. A Hold object (answered like a spinner, but stored with its end time in front of its
//! samples) is never written here.

use crate::rules::{MINIMUM_PLAYED_VOLUME, played_volume};
use dawsu_osu_format::{HitObject, ObjectKind, OsuFile};

/// How a circle or spinner's own volume part is treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OwnClass {
    /// No own volume: the object reads the green line.
    ReadsLine,
    /// An own volume of 1-5 (it plays at 5), or one the rules answer does not play: never changed.
    Frozen,
    /// An own volume above 5 that the rules answer plays: the rasterizer may set it.
    Writable,
}

/// The volume part of the object's sample field, read the way compile reads it (0 when missing).
pub(super) fn own_volume(o: &HitObject) -> i32 {
    o.hit_sample().map_or(0, |h| h.volume)
}

/// Classifies a circle or spinner's own volume `own`, cross-checked against the volumes the rules
/// answer plays for it (`played`): they must all equal the played value of `own`.
pub(super) fn classify(own: i32, played: &[i32]) -> OwnClass {
    if own <= 0 {
        return OwnClass::ReadsLine;
    }
    if own <= MINIMUM_PLAYED_VOLUME || played.iter().any(|v| *v != played_volume(own)) {
        return OwnClass::Frozen;
    }
    OwnClass::Writable
}

/// Writes `volume` into the own volume part of circle or spinner `o` in `out`. Returns false when
/// the object is neither, has no sample field, or the line refused the edit.
pub(super) fn write(out: &mut OsuFile, o: &HitObject, volume: i32, bank: &str) -> bool {
    let Some(h) = o.hit_sample() else { return false };
    let field = match o.kind() {
        ObjectKind::Circle => 5,
        ObjectKind::Spinner { .. } => 6,
        _ => return false,
    };
    let file = h.filename.as_deref().unwrap_or_default();
    let normal = if h.normal_set == 0 { bank.to_owned() } else { h.normal_set.to_string() };
    let sample = format!("{normal}:{}:{}:{volume}:{file}", h.addition_set, h.index);
    out.set_field(o.line(), field, &sample).is_ok()
}
