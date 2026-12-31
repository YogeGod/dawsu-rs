//! Lane and folder colours: a lane is grey until the mapper picks a colour; its header, tile and row
//! shades are that colour mixed into the canvas in OKLCH, so the hue stays.

use egui::Color32;

const CANVAS: &str = "#151515"; // --editor-canvas

fn is_hex(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

fn to_linear(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn to_gamma(c: f64) -> f64 {
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn channel(hex: &str, at: usize) -> f64 {
    f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap_or(0)) / 255.0
}

/// Björn Ottosson's OKLab, as lightness, chroma and hue in degrees.
fn to_oklch(hex: &str) -> [f64; 3] {
    let [r, g, b] = [1, 3, 5].map(|i| to_linear(channel(hex, i)));
    let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
    let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
    let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
    let big_l = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
    let a = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
    let bb = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
    [big_l, a.hypot(bb), bb.atan2(a).to_degrees()]
}

fn oklch_to_hex(big_l: f64, c: f64, h: f64) -> String {
    let (a, b) = (c * h.to_radians().cos(), c * h.to_radians().sin());
    let l = (big_l + 0.3963377774 * a + 0.2158037573 * b).powi(3);
    let m = (big_l - 0.1055613458 * a - 0.0638541728 * b).powi(3);
    let s = (big_l - 0.0894841775 * a - 1.291485548 * b).powi(3);
    let rgb = [
        4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
        -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
        -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
    ];
    // JS Math.round: halves go up, which for these non-negative values is f64::round.
    let byte = |c: f64| format!("{:02x}", (to_gamma(c).clamp(0.0, 1.0) * 255.0).round() as u8);
    format!("#{}", rgb.map(byte).concat())
}

/// `color-mix(in oklch, colour p%, base)`: the grey base has no hue, so the mix keeps the colour's.
pub fn mix_into_canvas(colour: &str, percent: f64, base: &str) -> String {
    if percent >= 100.0 {
        return colour.to_lowercase();
    }
    if percent <= 0.0 {
        return base.to_string();
    }
    let ([l1, c1, h], [l2, c2, _]) = (to_oklch(colour), to_oklch(base));
    let p = percent / 100.0;
    oklch_to_hex(l1 * p + l2 * (1.0 - p), c1 * p + c2 * (1.0 - p), h)
}

/// v3's lane lightness with no chroma: the lane the mapper has not coloured.
pub fn lane_grey() -> String {
    oklch_to_hex(0.70, 0.0, 0.0)
}

/// A lane's strip (its colour, or grey), icon tile 26 %, header 18 %, hover 28 %, selected 36 %.
#[derive(Clone, Debug, PartialEq)]
pub struct LaneShades {
    pub strip: String,
    pub tile: String,
    pub header: String,
    pub hover: String,
    pub selected: String,
}

pub fn lane_shades(colour: Option<&str>) -> LaneShades {
    let strip = colour.filter(|c| is_hex(c)).map_or_else(lane_grey, str::to_lowercase);
    let mix = |p| mix_into_canvas(&strip, p, CANVAS);
    LaneShades { tile: mix(26.0), header: mix(18.0), hover: mix(28.0), selected: mix(36.0), strip }
}

/// The Inspector's name for a picked colour, by its OKLCH hue (v3 8b); near-grey has none.
pub fn tint_name(colour: &str) -> &'static str {
    const BANDS: [(f64, &str); 13] = [
        (40.0, "Red"),
        (70.0, "Orange"),
        (100.0, "Amber"),
        (125.0, "Yellow"),
        (145.0, "Lime"),
        (165.0, "Green"),
        (190.0, "Teal"),
        (220.0, "Cyan"),
        (255.0, "Blue"),
        (285.0, "Indigo"),
        (315.0, "Violet"),
        (340.0, "Magenta"),
        (361.0, "Pink"),
    ];
    let [_, chroma, hue] = to_oklch(&colour.to_lowercase());
    if chroma < 0.02 {
        return "Grey";
    }
    let degrees = (hue + 360.0) % 360.0;
    BANDS.iter().find(|(limit, _)| degrees < *limit).map_or("Pink", |(_, name)| name)
}

const PALETTE_ROWS: [&str; 4] = [
    "d04932 db642b d78628 deab27 c9bc30 a6be32 70be3d 44ba4b 23b76c 21af91 24abb2 289dc9 388ada 5776d4 7464ce 945ac5 b751bb cc50a2",
    "b0412e b95728 b57326 bb9125 aa9f2c 8da12e 61a137 3d9e43 229b5e 20957c 239197 2686aa 3376b8 4c66b3 6457ae 7e4fa7 9b479e ac478a",
    "91392b 984b26 966124 9a7923 8d8429 76862b 538632 36833b 218150 1f7c68 21797e 24708d 2e6498 435794 554b90 6a458a 813f84 8f3e73",
    "74342a 794126 775125 7a6224 706a29 606b2a 476b2f 326935 226845 226456 236266 255c70 2c5378 3b4976 494173 583c6f 68386a 72385e",
];

/// The 72 swatches, row by row (4 rows of 18).
pub fn palette() -> Vec<String> {
    PALETTE_ROWS.iter().flat_map(|row| row.split(' ').map(|hex| format!("#{hex}"))).collect()
}

/// Ctrl+Alt+wheel on a lane's number: the next (or previous) swatch, through "no colour" between the
/// last swatch and the first. A colour that is not a swatch goes to the first (or last) one.
pub fn cycle_lane_colour(current: Option<&str>, delta: i32) -> Option<String> {
    let normalized = current.filter(|c| is_hex(c)).map(str::to_lowercase);
    let step = delta.signum();
    if step == 0 {
        return normalized;
    }
    let cycle: Vec<Option<String>> = std::iter::once(None).chain(palette().into_iter().map(Some)).collect();
    let Some(index) = cycle.iter().position(|c| *c == normalized) else {
        let swatches = palette();
        return Some(if step > 0 { swatches[0].clone() } else { swatches[swatches.len() - 1].clone() });
    };
    let n = cycle.len() as i32;
    cycle[((index as i32 + step + n) % n) as usize].clone()
}

/// JS `Math.round`: halves go up.
pub fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// JS `toFixed`: the value's exact decimal digits rounded at `digits`, a half going up (Rust's
/// formatting sends an exact half to even, and scaling first rounds 7.3499… up).
pub fn fixed(v: f64, digits: usize) -> String {
    if !v.is_finite() {
        return format!("{v}");
    }
    // 60 places hold every digit of an f64 below 1e21 (JS writes larger ones in exponent form).
    let exact = format!("{:.60}", v.abs());
    let (int, frac) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut kept: Vec<u8> = int.bytes().chain(frac.bytes().take(digits)).collect();
    if frac.as_bytes().get(digits).is_some_and(|d| *d >= b'5') {
        let mut i = kept.len();
        loop {
            if i == 0 {
                kept.insert(0, b'1');
                break;
            }
            i -= 1;
            if kept[i] == b'9' {
                kept[i] = b'0';
            } else {
                kept[i] += 1;
                break;
            }
        }
    }
    let int_len = kept.len() - digits;
    let mut out = String::from(if v < 0.0 { "-" } else { "" });
    out.push_str(std::str::from_utf8(&kept[..int_len]).unwrap_or("0"));
    if digits > 0 {
        out.push('.');
        out.push_str(std::str::from_utf8(&kept[int_len..]).unwrap_or(""));
    }
    out
}

/// JS `Number(text)`: trimmed, empty is 0, `0x`/`0o`/`0b` and `Infinity` read, anything else NaN.
pub fn js_number(text: &str) -> f64 {
    let t = text.trim();
    if t.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
        if let Some(digits) = t.strip_prefix(prefix) {
            return u64::from_str_radix(digits, radix).map_or(f64::NAN, |n| n as f64);
        }
    }
    match t.trim_start_matches(['+', '-']) {
        "Infinity" => return if t.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY },
        rest if rest.chars().any(|c| c.is_alphabetic() && c != 'e' && c != 'E') => return f64::NAN,
        _ => {}
    }
    t.parse().unwrap_or(f64::NAN)
}

/// A `#rrggbb` hex as an egui colour (grey for anything else), with `alpha`.
pub fn colour32(hex: &str, alpha: u8) -> Color32 {
    if !is_hex(hex) {
        return Color32::from_rgba_unmultiplied(0x9e, 0x9e, 0x9e, alpha);
    }
    let byte = |at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap_or(0);
    Color32::from_rgba_unmultiplied(byte(1), byte(3), byte(5), alpha)
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-ui/unit/colour.rs"]
mod tests;
