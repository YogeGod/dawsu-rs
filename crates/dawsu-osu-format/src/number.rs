//! Numbers read the way lazer reads them (Responsibility 8): lazer's `Parsing` class at the
//! pin, `osu.Game/Beatmaps/Formats/Parsing.cs:14-50` (ppy/osu 131fe72, unchanged since b77b028).
//! Follows osu!lazer (ppy/osu) at 131fe72a15581049401a588a13684938d4d0e0c7; copyright (c) ppy Pty Ltd <contact@ppy.sh>, MIT Licence (ADR 0027, THIRD-PARTY-NOTICES.md).

/// `Parsing.MAX_PARSE_VALUE`: `int.MaxValue`.
pub const MAX_PARSE_VALUE: f64 = i32::MAX as f64;
/// `Parsing.MAX_COORDINATE_VALUE`.
pub const MAX_COORDINATE_VALUE: f64 = 131_072.0;

/// .NET's number parsing allows leading and trailing white space.
fn trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\u{000B}')
}

/// `Parsing.ParseInt`: a whole number; a decimal point fails, as `int.Parse` does.
pub fn parse_int(s: &str) -> Result<i32, String> {
    let t = trim(s);
    let v: i64 = t.parse().map_err(|_| format!("\"{s}\" is not a whole number"))?;
    let limit = i64::from(i32::MAX);
    if v < -limit {
        return Err(format!("\"{s}\" is too low"));
    }
    if v > limit {
        return Err(format!("\"{s}\" is too high"));
    }
    Ok(v as i32)
}

fn parse_decimal(s: &str) -> Result<f64, String> {
    let t = trim(s);
    // Rust also accepts "inf" and "infinity"; they fail the range check below, as in lazer.
    t.parse::<f64>().map_err(|_| format!("\"{s}\" is not a number"))
}

/// `Parsing.ParseDouble`.
pub fn parse_double(s: &str, limit: f64, allow_nan: bool) -> Result<f64, String> {
    let v = parse_decimal(s)?;
    if v < -limit {
        return Err(format!("\"{s}\" is too low"));
    }
    if v > limit {
        return Err(format!("\"{s}\" is too high"));
    }
    if !allow_nan && v.is_nan() {
        return Err(format!("\"{s}\" is not a number"));
    }
    Ok(v)
}

/// `Parsing.ParseFloat`.
pub fn parse_float(s: &str, limit: f64) -> Result<f32, String> {
    let t = trim(s);
    let v: f32 = t.parse().map_err(|_| format!("\"{s}\" is not a number"))?;
    if f64::from(v) < -limit {
        return Err(format!("\"{s}\" is too low"));
    }
    if f64::from(v) > limit {
        return Err(format!("\"{s}\" is too high"));
    }
    if v.is_nan() {
        return Err(format!("\"{s}\" is not a number"));
    }
    Ok(v)
}

/// C#'s `int.TryParse(s, out int v)`: 0 when it cannot be read.
pub fn try_parse_int(s: &str) -> i32 {
    trim(s).parse::<i32>().unwrap_or(0)
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-osu-format/unit/number.rs"]
mod tests;
