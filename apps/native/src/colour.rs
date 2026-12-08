//! Lane and folder colours (ported from `ui/src/lib/colour.js`, v3 §4, ADR 0068): a lane is grey
//! until the mapper picks a colour; its header, tile and row shades are that colour mixed into the
//! canvas in OKLCH, so the hue stays.

use eframe::egui::Color32;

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
pub(crate) fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

/// JS `toFixed`: the value's exact decimal digits rounded at `digits`, a half going up (Rust's
/// formatting sends an exact half to even, and scaling first rounds 7.3499… up).
pub fn fixed(v: f64, digits: usize) -> String {
    if !v.is_finite() {
        return js_number_text(v);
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

/// A number as JS writes it (no `.0` on a whole number).
pub fn js_number_text(v: f64) -> String {
    if v.is_nan() {
        "NaN".into()
    } else if v.fract() == 0.0 && v.abs() < 1e21 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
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
mod tests {
    use super::*;

    #[test]
    fn js_number_helpers_match_js() {
        assert_eq!(fixed(1.005, 2), "1.00");
        assert_eq!(fixed(2.5, 0), "3");
        assert_eq!(fixed(9.995, 2), "9.99");
        assert_eq!(fixed(9.96, 1), "10.0");
        assert_eq!(fixed(-0.25, 1), "-0.3");
        assert_eq!(fixed(f64::INFINITY, 2), "inf");
        assert_eq!(js_number_text(3.0), "3");
        assert_eq!(js_number_text(f64::NAN), "NaN");
        assert_eq!(js_number(" 0x1f "), 31.0);
        assert_eq!(js_number(""), 0.0);
        assert_eq!(js_number("-Infinity"), f64::NEG_INFINITY);
        assert!(js_number("12px").is_nan());
    }

    // Recorded from the original: ui/src/lib/colour.js run in Node (2026-11-30).
    const SHADES: [(Option<&str>, [&str; 5]); 84] = [
        (Some("#d04932"), ["#d04932", "#41241f", "#33201c", "#45261f", "#532a22"]),
        (Some("#db642b"), ["#db642b", "#43291f", "#34231c", "#472b1f", "#563122"]),
        (Some("#d78628"), ["#d78628", "#413020", "#33271d", "#453220", "#543b23"]),
        (Some("#deab27"), ["#deab27", "#423821", "#342d1e", "#463b22", "#554625"]),
        (Some("#c9bc30"), ["#c9bc30", "#3d3b23", "#302f1f", "#413e23", "#4e4b27"]),
        (Some("#a6be32"), ["#a6be32", "#363c22", "#2b2f1f", "#393f23", "#444c26"]),
        (Some("#70be3d"), ["#70be3d", "#2b3c23", "#242f1f", "#2d3f24", "#344c28"]),
        (Some("#44ba4b"), ["#44ba4b", "#253b25", "#202f20", "#263e26", "#2a4b2a"]),
        (Some("#23b76c"), ["#23b76c", "#223a2a", "#1e2e24", "#223d2c", "#254a33"]),
        (Some("#21af91"), ["#21af91", "#213832", "#1e2d28", "#223b34", "#25473d"]),
        (Some("#24abb2"), ["#24abb2", "#213839", "#1e2c2d", "#223a3c", "#254648"]),
        (Some("#289dc9"), ["#289dc9", "#21353e", "#1d2b31", "#213741", "#24424f"]),
        (Some("#388ada"), ["#388ada", "#213142", "#1d2834", "#223346", "#253c55"]),
        (Some("#5776d4"), ["#5776d4", "#252d41", "#202533", "#262e44", "#2b3653"]),
        (Some("#7464ce"), ["#7464ce", "#2b2940", "#242332", "#2c2a43", "#343151"]),
        (Some("#945ac5"), ["#945ac5", "#32273e", "#292131", "#352841", "#3e2e4e"]),
        (Some("#b751bb"), ["#b751bb", "#3b263b", "#2f212f", "#3e273e", "#4a2c4b"]),
        (Some("#cc50a2"), ["#cc50a2", "#402535", "#32212b", "#432738", "#512c43"]),
        (Some("#b0412e"), ["#b0412e", "#3a221d", "#2f1e1b", "#3d231e", "#492720"]),
        (Some("#b95728"), ["#b95728", "#3c261d", "#2f211b", "#3f281e", "#4b2d20"]),
        (Some("#b57326"), ["#b57326", "#3a2c1e", "#2e251b", "#3d2d1e", "#493520"]),
        (Some("#bb9125"), ["#bb9125", "#3b321f", "#2f291c", "#3e3420", "#4b3e22"]),
        (Some("#aa9f2c"), ["#aa9f2c", "#373520", "#2c2b1d", "#3a3821", "#454224"]),
        (Some("#8da12e"), ["#8da12e", "#313520", "#282b1d", "#333821", "#3c4324"]),
        (Some("#61a137"), ["#61a137", "#283521", "#222b1d", "#293822", "#2f4325"]),
        (Some("#3d9e43"), ["#3d9e43", "#223522", "#1e2b1e", "#233723", "#274227"]),
        (Some("#229b5e"), ["#229b5e", "#1f3427", "#1d2a21", "#203728", "#22412e"]),
        (Some("#20957c"), ["#20957c", "#1f332d", "#1c2925", "#20352f", "#223f37"]),
        (Some("#239197"), ["#239197", "#1f3233", "#1c2929", "#203435", "#223e3f"]),
        (Some("#2686aa"), ["#2686aa", "#1f3037", "#1c272c", "#1f323a", "#223a45"]),
        (Some("#3376b8"), ["#3376b8", "#1f2c3b", "#1c252f", "#202e3e", "#22364a"]),
        (Some("#4c66b3"), ["#4c66b3", "#22293a", "#1e232e", "#232a3d", "#283149"]),
        (Some("#6457ae"), ["#6457ae", "#272639", "#21212d", "#29273c", "#2f2c47"]),
        (Some("#7e4fa7"), ["#7e4fa7", "#2d2437", "#261f2c", "#2f253a", "#382a45"]),
        (Some("#9b479e"), ["#9b479e", "#352335", "#2b1f2b", "#372437", "#412842"]),
        (Some("#ac478a"), ["#ac478a", "#392330", "#2e1f28", "#3c2432", "#47283b"]),
        (Some("#91392b"), ["#91392b", "#33201c", "#2a1c1a", "#36201c", "#3f231e"]),
        (Some("#984b26"), ["#984b26", "#34231c", "#2b1f1a", "#37241c", "#41281e"]),
        (Some("#966124"), ["#966124", "#33281c", "#2a221a", "#36291d", "#402f1e"]),
        (Some("#9a7923"), ["#9a7923", "#342d1d", "#2a251b", "#362f1e", "#403620"]),
        (Some("#8d8429"), ["#8d8429", "#312f1e", "#28271c", "#33311f", "#3c3a21"]),
        (Some("#76862b"), ["#76862b", "#2c301e", "#24271c", "#2d321f", "#353a21"]),
        (Some("#538632"), ["#538632", "#25301f", "#20271c", "#26321f", "#2b3a22"]),
        (Some("#36833b"), ["#36833b", "#202f20", "#1d271d", "#213121", "#233a24"]),
        (Some("#218150"), ["#218150", "#1d2e24", "#1b261f", "#1e3125", "#203929"]),
        (Some("#1f7c68"), ["#1f7c68", "#1d2d29", "#1b2622", "#1d2f2a", "#1f3731"]),
        (Some("#21797e"), ["#21797e", "#1d2d2e", "#1b2526", "#1e2f30", "#1f3638"]),
        (Some("#24708d"), ["#24708d", "#1d2b31", "#1b2428", "#1d2c33", "#1f333c"]),
        (Some("#2e6498"), ["#2e6498", "#1d2834", "#1b222a", "#1e2a36", "#203040"]),
        (Some("#435794"), ["#435794", "#202533", "#1d2029", "#212735", "#252c3f"]),
        (Some("#554b90"), ["#554b90", "#242332", "#1f1f29", "#252434", "#2a283e"]),
        (Some("#6a458a"), ["#6a458a", "#292131", "#231e28", "#2b2233", "#31263c"]),
        (Some("#813f84"), ["#813f84", "#2f202f", "#271d27", "#312131", "#39253a"]),
        (Some("#8f3e73"), ["#8f3e73", "#32202b", "#291d24", "#35212d", "#3e2534"]),
        (Some("#74342a"), ["#74342a", "#2c1e1b", "#251b19", "#2e1e1b", "#36211d"]),
        (Some("#794126"), ["#794126", "#2d201b", "#261d19", "#2f211b", "#37251d"]),
        (Some("#775125"), ["#775125", "#2c241b", "#251f19", "#2e251b", "#362a1d"]),
        (Some("#7a6224"), ["#7a6224", "#2d281c", "#25221a", "#2f291c", "#362f1e"]),
        (Some("#706a29"), ["#706a29", "#2a291c", "#24231a", "#2c2b1d", "#33311f"]),
        (Some("#606b2a"), ["#606b2a", "#272a1c", "#21231a", "#282b1d", "#2e321f"]),
        (Some("#476b2f"), ["#476b2f", "#222a1d", "#1e231b", "#232b1e", "#263220"]),
        (Some("#326935"), ["#326935", "#1e291e", "#1b231b", "#1e2b1e", "#213121"]),
        (Some("#226845"), ["#226845", "#1c2921", "#1a231d", "#1c2a22", "#1e3126"]),
        (Some("#226456"), ["#226456", "#1b2825", "#1a2220", "#1c2926", "#1d302b"]),
        (Some("#236266"), ["#236266", "#1c2728", "#1a2222", "#1c292a", "#1e2f30"]),
        (Some("#255c70"), ["#255c70", "#1b262b", "#1a2124", "#1c282c", "#1e2d33"]),
        (Some("#2c5378"), ["#2c5378", "#1c242d", "#1a1f25", "#1c252e", "#1e2a36"]),
        (Some("#3b4976"), ["#3b4976", "#1e222c", "#1b1e25", "#1f232e", "#222736"]),
        (Some("#494173"), ["#494173", "#21202c", "#1d1d24", "#22212d", "#262535"]),
        (Some("#583c6f"), ["#583c6f", "#251f2b", "#201c24", "#26202c", "#2c2333"]),
        (Some("#68386a"), ["#68386a", "#291e29", "#231c23", "#2b1f2b", "#312232"]),
        (Some("#72385e"), ["#72385e", "#2c1e26", "#251c21", "#2e1f28", "#35222e"]),
        (None, ["#9e9e9e", "#343434", "#2a2a2a", "#373737", "#414141"]),
        (Some(""), ["#9e9e9e", "#343434", "#2a2a2a", "#373737", "#414141"]),
        (Some("#ABCDEF"), ["#abcdef", "#373e46", "#2c3136", "#3a424a", "#46505a"]),
        (Some("#000000"), ["#000000", "#0a0a0a", "#0d0d0d", "#090909", "#060606"]),
        (Some("#ffffff"), ["#ffffff", "#494949", "#383838", "#4d4d4d", "#5f5f5f"]),
        (Some("#808080"), ["#808080", "#2e2e2e", "#262626", "#303030", "#383838"]),
        (Some("#7f7f80"), ["#7f7f80", "#2e2e2e", "#262626", "#303030", "#383838"]),
        (Some("red"), ["#9e9e9e", "#343434", "#2a2a2a", "#373737", "#414141"]),
        (Some("#12345"), ["#9e9e9e", "#343434", "#2a2a2a", "#373737", "#414141"]),
        (Some("#ff0000"), ["#ff0000", "#4c211b", "#3b1e1a", "#51221c", "#62241c"]),
        (Some("#00ff00"), ["#00ff00", "#254a23", "#21391f", "#264e24", "#296026"]),
        (Some("#0000ff"), ["#0000ff", "#0f224b", "#121e3a", "#0f2250", "#0c2462"]),
    ];
    const TINTS: [(&str, &str); 80] = [
        ("#d04932", "Red"),
        ("#db642b", "Orange"),
        ("#d78628", "Orange"),
        ("#deab27", "Amber"),
        ("#c9bc30", "Yellow"),
        ("#a6be32", "Yellow"),
        ("#70be3d", "Lime"),
        ("#44ba4b", "Lime"),
        ("#23b76c", "Green"),
        ("#21af91", "Teal"),
        ("#24abb2", "Cyan"),
        ("#289dc9", "Blue"),
        ("#388ada", "Blue"),
        ("#5776d4", "Indigo"),
        ("#7464ce", "Violet"),
        ("#945ac5", "Violet"),
        ("#b751bb", "Magenta"),
        ("#cc50a2", "Pink"),
        ("#b0412e", "Red"),
        ("#b95728", "Orange"),
        ("#b57326", "Orange"),
        ("#bb9125", "Amber"),
        ("#aa9f2c", "Yellow"),
        ("#8da12e", "Yellow"),
        ("#61a137", "Lime"),
        ("#3d9e43", "Lime"),
        ("#229b5e", "Green"),
        ("#20957c", "Teal"),
        ("#239197", "Cyan"),
        ("#2686aa", "Blue"),
        ("#3376b8", "Blue"),
        ("#4c66b3", "Indigo"),
        ("#6457ae", "Violet"),
        ("#7e4fa7", "Violet"),
        ("#9b479e", "Magenta"),
        ("#ac478a", "Pink"),
        ("#91392b", "Red"),
        ("#984b26", "Orange"),
        ("#966124", "Orange"),
        ("#9a7923", "Amber"),
        ("#8d8429", "Yellow"),
        ("#76862b", "Yellow"),
        ("#538632", "Lime"),
        ("#36833b", "Lime"),
        ("#218150", "Green"),
        ("#1f7c68", "Teal"),
        ("#21797e", "Cyan"),
        ("#24708d", "Blue"),
        ("#2e6498", "Blue"),
        ("#435794", "Indigo"),
        ("#554b90", "Violet"),
        ("#6a458a", "Violet"),
        ("#813f84", "Magenta"),
        ("#8f3e73", "Pink"),
        ("#74342a", "Red"),
        ("#794126", "Orange"),
        ("#775125", "Orange"),
        ("#7a6224", "Amber"),
        ("#706a29", "Yellow"),
        ("#606b2a", "Yellow"),
        ("#476b2f", "Lime"),
        ("#326935", "Lime"),
        ("#226845", "Green"),
        ("#226456", "Teal"),
        ("#236266", "Cyan"),
        ("#255c70", "Blue"),
        ("#2c5378", "Blue"),
        ("#3b4976", "Indigo"),
        ("#494173", "Violet"),
        ("#583c6f", "Violet"),
        ("#68386a", "Magenta"),
        ("#72385e", "Pink"),
        ("#ABCDEF", "Blue"),
        ("#000000", "Grey"),
        ("#ffffff", "Grey"),
        ("#808080", "Grey"),
        ("#7f7f80", "Grey"),
        ("#ff0000", "Red"),
        ("#00ff00", "Lime"),
        ("#0000ff", "Indigo"),
    ];
    const CYCLES: [(Option<&str>, i32, Option<&str>); 40] = [
        (None, 1, Some("#d04932")),
        (None, -1, Some("#72385e")),
        (None, 0, None),
        (None, 5, Some("#d04932")),
        (None, -3, Some("#72385e")),
        (Some("#d04932"), 1, Some("#db642b")),
        (Some("#d04932"), -1, None),
        (Some("#d04932"), 0, Some("#d04932")),
        (Some("#d04932"), 5, Some("#db642b")),
        (Some("#d04932"), -3, None),
        (Some("#cc50a2"), 1, Some("#b0412e")),
        (Some("#cc50a2"), -1, Some("#b751bb")),
        (Some("#cc50a2"), 0, Some("#cc50a2")),
        (Some("#cc50a2"), 5, Some("#b0412e")),
        (Some("#cc50a2"), -3, Some("#b751bb")),
        (Some("#72385e"), 1, None),
        (Some("#72385e"), -1, Some("#68386a")),
        (Some("#72385e"), 0, Some("#72385e")),
        (Some("#72385e"), 5, None),
        (Some("#72385e"), -3, Some("#68386a")),
        (Some("#ABCDEF"), 1, Some("#d04932")),
        (Some("#ABCDEF"), -1, Some("#72385e")),
        (Some("#ABCDEF"), 0, Some("#abcdef")),
        (Some("#ABCDEF"), 5, Some("#d04932")),
        (Some("#ABCDEF"), -3, Some("#72385e")),
        (Some("#D04932"), 1, Some("#db642b")),
        (Some("#D04932"), -1, None),
        (Some("#D04932"), 0, Some("#d04932")),
        (Some("#D04932"), 5, Some("#db642b")),
        (Some("#D04932"), -3, None),
        (Some("bad"), 1, Some("#d04932")),
        (Some("bad"), -1, Some("#72385e")),
        (Some("bad"), 0, None),
        (Some("bad"), 5, Some("#d04932")),
        (Some("bad"), -3, Some("#72385e")),
        (Some("#000000"), 1, Some("#d04932")),
        (Some("#000000"), -1, Some("#72385e")),
        (Some("#000000"), 0, Some("#000000")),
        (Some("#000000"), 5, Some("#d04932")),
        (Some("#000000"), -3, Some("#72385e")),
    ];
    const MIXES: [(&str, f64, &str); 45] = [
        ("#d04932", -5.0, "#151515"),
        ("#d04932", 0.0, "#151515"),
        ("#d04932", 8.0, "#221a18"),
        ("#d04932", 18.0, "#33201c"),
        ("#d04932", 26.0, "#41241f"),
        ("#d04932", 50.0, "#6d3126"),
        ("#d04932", 99.0, "#ce4932"),
        ("#d04932", 100.0, "#d04932"),
        ("#d04932", 120.0, "#d04932"),
        ("#289dc9", -5.0, "#151515"),
        ("#289dc9", 0.0, "#151515"),
        ("#289dc9", 8.0, "#191e21"),
        ("#289dc9", 18.0, "#1d2b31"),
        ("#289dc9", 26.0, "#21353e"),
        ("#289dc9", 50.0, "#285468"),
        ("#289dc9", 99.0, "#289bc7"),
        ("#289dc9", 100.0, "#289dc9"),
        ("#289dc9", 120.0, "#289dc9"),
        ("#72385e", -5.0, "#151515"),
        ("#72385e", 0.0, "#151515"),
        ("#72385e", 8.0, "#1c181a"),
        ("#72385e", 18.0, "#251c21"),
        ("#72385e", 26.0, "#2c1e26"),
        ("#72385e", 50.0, "#422738"),
        ("#72385e", 99.0, "#71385d"),
        ("#72385e", 100.0, "#72385e"),
        ("#72385e", 120.0, "#72385e"),
        ("#ffffff", -5.0, "#151515"),
        ("#ffffff", 0.0, "#151515"),
        ("#ffffff", 8.0, "#242424"),
        ("#ffffff", 18.0, "#383838"),
        ("#ffffff", 26.0, "#494949"),
        ("#ffffff", 50.0, "#7f7f7f"),
        ("#ffffff", 99.0, "#fcfcfc"),
        ("#ffffff", 100.0, "#ffffff"),
        ("#ffffff", 120.0, "#ffffff"),
        ("#ABCDEF", -5.0, "#151515"),
        ("#ABCDEF", 0.0, "#151515"),
        ("#ABCDEF", 8.0, "#1f2123"),
        ("#ABCDEF", 18.0, "#2c3136"),
        ("#ABCDEF", 26.0, "#373e46"),
        ("#ABCDEF", 50.0, "#5a6978"),
        ("#ABCDEF", 99.0, "#a9cbec"),
        ("#ABCDEF", 100.0, "#abcdef"),
        ("#ABCDEF", 120.0, "#abcdef"),
    ];

    #[test]
    fn colours_match_the_js() {
        assert_eq!(lane_grey(), "#9e9e9e");
        assert_eq!(mix_into_canvas(&lane_grey(), 0.0, CANVAS), CANVAS);
        assert_eq!(
            palette(),
            [
                "#d04932", "#db642b", "#d78628", "#deab27", "#c9bc30", "#a6be32", "#70be3d", "#44ba4b", "#23b76c", "#21af91", "#24abb2", "#289dc9", "#388ada",
                "#5776d4", "#7464ce", "#945ac5", "#b751bb", "#cc50a2", "#b0412e", "#b95728", "#b57326", "#bb9125", "#aa9f2c", "#8da12e", "#61a137", "#3d9e43",
                "#229b5e", "#20957c", "#239197", "#2686aa", "#3376b8", "#4c66b3", "#6457ae", "#7e4fa7", "#9b479e", "#ac478a", "#91392b", "#984b26", "#966124",
                "#9a7923", "#8d8429", "#76862b", "#538632", "#36833b", "#218150", "#1f7c68", "#21797e", "#24708d", "#2e6498", "#435794", "#554b90", "#6a458a",
                "#813f84", "#8f3e73", "#74342a", "#794126", "#775125", "#7a6224", "#706a29", "#606b2a", "#476b2f", "#326935", "#226845", "#226456", "#236266",
                "#255c70", "#2c5378", "#3b4976", "#494173", "#583c6f", "#68386a", "#72385e"
            ]
        );
        for (colour, [strip, tile, header, hover, selected]) in SHADES {
            assert_eq!(
                lane_shades(colour),
                LaneShades { strip: strip.into(), tile: tile.into(), header: header.into(), hover: hover.into(), selected: selected.into() },
                "{colour:?}"
            );
        }
        for (colour, name) in TINTS {
            assert_eq!(tint_name(colour), name, "{colour}");
        }
        for (colour, delta, want) in CYCLES {
            assert_eq!(cycle_lane_colour(colour, delta).as_deref(), want, "{colour:?} {delta}");
        }
        for (colour, percent, want) in MIXES {
            assert_eq!(mix_into_canvas(colour, percent, CANVAS), want, "{colour} {percent}");
        }
    }
}
