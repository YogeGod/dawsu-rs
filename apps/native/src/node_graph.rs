//! The node graph window's helpers (MAP.md W4-3, Tauri `lib/node-graph.js`): plain-English block
//! names, block geometry on the patchbay, the Simple Flow model, parameter parsing and the viewer
//! overlay. The window itself is `graph_window.rs`.

use dawsu_application::node_graph::{LinkView, NodePositionInput, NodeSummaryView, NodeView, SlotView};
use dawsu_application::{NodeGraphView, ViewerOverlay};
use serde_json::Value;
use std::cmp::Ordering;

pub const NODE_WIDTH: f64 = 200.0;
pub const NODE_HEADER_H: f64 = 26.0;
pub const SOCKET_ROW_H: f64 = 20.0;
pub const NODE_PAD_BOTTOM: f64 = 10.0;

pub const BEAT_DIVISORS: [i64; 8] = [1, 2, 3, 4, 6, 8, 12, 16];

/// `BAND_PRESETS`: id, label, low and high Hz.
pub const BAND_PRESETS: [(&str, &str, f64, f64); 6] = [
    ("sub", "Sub 20–80 Hz", 20.0, 80.0),
    ("kick", "Kick 30–120 Hz", 30.0, 120.0),
    ("punch", "Punch 80–220 Hz", 80.0, 220.0),
    ("body", "Body 150–400 Hz", 150.0, 400.0),
    ("wires", "Snare Snap 1.5–5k", 1500.0, 5000.0),
    ("hat", "Hi-Hat 7–11 kHz", 7000.0, 11000.0),
];

/// `RECIPE_OPTIONS`: the starter graphs.
pub const RECIPE_OPTIONS: [(&str, &str); 5] = [
    ("classic", "Kicks & Snares (Classic)"),
    ("simple_kick", "Simple Kick (5 steps)"),
    ("simple_hihat", "Simple Hi-Hat"),
    ("drum_stem", "Drum Stem (Fast)"),
    ("empty", "Blank Graph"),
];

/// One parameter's label, control and whether it sits under Advanced.
pub struct Param {
    pub id: &'static str,
    pub label: &'static str,
    pub control: &'static str,
    pub advanced: bool,
}

/// A block type's plain-English name, stage, description and parameters (`nodeMeta`).
pub struct Meta {
    pub title: String,
    pub stage: &'static str,
    pub description: &'static str,
    pub params: &'static [Param],
}

pub fn node_meta(type_id: &str) -> Meta {
    let (title, stage, description, params): (&str, &str, &str, &'static [Param]) = match type_id {
        "input.song" => ("Song Audio", "source", "Reads the current beatmap's main audio track.", &[]),
        "input.file" => ("Audio / Stem File", "source", "Reads a separate audio or drum stem file from disk.", &[
            Param { id: "path", label: "Audio file", control: "file", advanced: false },
            Param { id: "offsetMs", label: "Stem offset (ms)", control: "number", advanced: false },
            Param { id: "expectLengthOfSong", label: "Match song length", control: "bool", advanced: true },
        ]),
        "input.timing" => ("Beat Grid", "source", "Reads red timing lines (BPM) from the active difficulty.", &[]),
        "input.range" => ("Time Range", "source", "Passes either your L–R selection or the full song.", &[Param { id: "mode", label: "Range", control: "enum", advanced: false }]),
        "audio.mono" => ("Mix to Mono", "listen", "Converts stereo audio to mono and normalises loudness.", &[
            Param { id: "mix", label: "Channel mix", control: "enum", advanced: false },
            Param { id: "peakNormalise", label: "Normalise peak", control: "bool", advanced: false },
            Param { id: "normaliseOver", label: "Normalise over", control: "enum", advanced: true },
            Param { id: "silenceBelow", label: "Silence floor", control: "number", advanced: true },
        ]),
        "audio.filter" => ("Audio Filter", "listen", "Filters out unwanted low or high frequencies.", &[
            Param { id: "mode", label: "Filter type", control: "enum", advanced: false },
            Param { id: "loHz", label: "Low cutoff (Hz)", control: "number", advanced: false },
            Param { id: "hiHz", label: "High cutoff (Hz)", control: "number", advanced: false },
            Param { id: "q", label: "Resonance (Q)", control: "number", advanced: true },
        ]),
        "spectral.stft" => ("Frequency Map", "listen", "Splits audio into short frequency slices (STFT).", &[
            Param { id: "hopMs", label: "Time step (ms)", control: "number", advanced: false },
            Param { id: "maxHz", label: "Max Hz", control: "number", advanced: false },
            Param { id: "window", label: "FFT size", control: "integer", advanced: true },
            Param { id: "windowShape", label: "Window shape", control: "enum", advanced: true },
            Param { id: "minHops", label: "Min frames", control: "integer", advanced: true },
        ]),
        "spectral.hpss" => ("Isolate Drums", "listen", "Separates sharp drum hits from vocals, guitars, and pads.", &[
            Param { id: "keep", label: "Keep component", control: "enum", advanced: false },
            Param { id: "medianHalf", label: "Separation strength", control: "integer", advanced: true },
            Param { id: "mask", label: "Mask mode", control: "enum", advanced: true },
            Param { id: "epsilon", label: "Epsilon", control: "number", advanced: true },
        ]),
        "onset.flux" => ("Listen to Band", "listen", "Measures sudden energy spikes inside one frequency band.", &[
            Param { id: "loHz", label: "Low Hz", control: "number", advanced: false },
            Param { id: "hiHz", label: "High Hz", control: "number", advanced: false },
            Param { id: "compression", label: "Log compression", control: "number", advanced: true },
            Param { id: "maxBins", label: "Spectral width", control: "integer", advanced: true },
            Param { id: "normalise", label: "Normalise", control: "enum", advanced: true },
            Param { id: "normaliseOver", label: "Normalise over", control: "enum", advanced: true },
        ]),
        "curve.math" => ("Combine Curves", "listen", "Blends two energy curves together (multiply, add, or mean).", &[
            Param { id: "op", label: "Combine mode", control: "enum", advanced: false },
            Param { id: "factor", label: "Scale factor", control: "number", advanced: true },
            Param { id: "normalise", label: "Normalise", control: "enum", advanced: true },
            Param { id: "normaliseOver", label: "Normalise over", control: "enum", advanced: true },
        ]),
        "events.peaks" => ("Pick Hits", "detect", "Finds sharp peaks above the sensitivity line.", &[
            Param { id: "threshold", label: "Sensitivity", control: "sensitivity", advanced: false },
            Param { id: "minGapMs", label: "Min gap (ms)", control: "number", advanced: false },
            Param { id: "tag", label: "Hit tag", control: "text", advanced: false },
            Param { id: "floorScale", label: "Noise floor scale", control: "number", advanced: true },
            Param { id: "deltaScale", label: "Delta threshold", control: "number", advanced: true },
            Param { id: "maxHalfFrames", label: "Peak window", control: "integer", advanced: true },
            Param { id: "meanBefore", label: "Lookback frames", control: "integer", advanced: true },
            Param { id: "meanAfter", label: "Lookahead frames", control: "integer", advanced: true },
            Param { id: "biasMs", label: "Timing nudge (ms)", control: "number", advanced: true },
        ]),
        "events.sample_time" => ("Beat Grid Events", "detect", "Generates regular hits every 1/N beat.", &[Param { id: "divisors", label: "Divisors", control: "divisors", advanced: false }, Param { id: "tag", label: "Tag", control: "text", advanced: false }]),
        "events.measure" => ("Measure Curve", "detect", "Attaches energy values from another band to each hit.", &[
            Param { id: "name", label: "Measure name", control: "text", advanced: false },
            Param { id: "halfFrames", label: "Window frames", control: "integer", advanced: true },
            Param { id: "reduce", label: "Reducer", control: "enum", advanced: true },
        ]),
        "events.condition" => ("Filter / Bleed Guard", "detect", "Keeps or drops hits using energy rules (stops kick bleed).", &[Param { id: "action", label: "Action", control: "enum", advanced: false }, Param { id: "clauses", label: "Rules (JSON)", control: "json", advanced: true }]),
        "events.merge" => ("Merge Hits", "detect", "Combines multiple hit streams into one timeline.", &[]),
        "events.snap" => ("Snap to Beat", "detect", "Aligns hits to nearest osu! beat lines and measures lag.", &[
            Param { id: "divisors", label: "Allowed divisions", control: "divisors", advanced: false },
            Param { id: "toleranceMs", label: "Snap window (ms)", control: "number", advanced: false },
            Param { id: "measureLag", label: "Auto lag align", control: "bool", advanced: false },
            Param { id: "dropOffGrid", label: "Drop off-grid hits", control: "bool", advanced: false },
            Param { id: "maxLagMs", label: "Max auto lag (ms)", control: "number", advanced: true },
            Param { id: "minEventsForLag", label: "Min hits for lag", control: "integer", advanced: true },
            Param { id: "lagRefineWindowMs", label: "Lag refine window", control: "number", advanced: true },
            Param { id: "lagRefinePasses", label: "Lag refine passes", control: "integer", advanced: true },
        ]),
        "output.lane" => ("Hitsound Lane", "output", "Sends hits to a named output slot bound to your beatmap.", &[Param { id: "slot", label: "Slot name", control: "text", advanced: false }, Param { id: "tagFilter", label: "Only keep tag", control: "text", advanced: false }]),
        "output.viewer" => ("Timeline Viewer", "output", "Displays any curve or hit list directly over the timeline.", &[Param { id: "label", label: "Viewer label", control: "text", advanced: false }]),
        _ => {
            let stage = if type_id.starts_with("input.") {
                "source"
            } else if type_id.starts_with("output.") {
                "output"
            } else if type_id.starts_with("events.") {
                "detect"
            } else {
                "listen"
            };
            return Meta { title: type_id.to_string(), stage, description: "", params: &[] };
        }
    };
    Meta { title: title.to_string(), stage, description, params }
}

/// A parameter's label, control and Advanced flag (`paramMeta`; an unknown one is its id, `auto`).
pub fn param_meta(type_id: &str, param: &str) -> (String, &'static str, bool) {
    node_meta(type_id).params.iter().find(|p| p.id == param).map_or((param.to_string(), "auto", false), |p| (p.label.to_string(), p.control, p.advanced))
}

/// JS `Math.round`: halves go up.
fn js_round(v: f64) -> f64 {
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

/// JS `Number(value)` of a parameter's JSON value.
fn value_number(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => js_number(s),
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Null => 0.0,
        _ => f64::NAN,
    }
}

/// JS `String(value)` of a parameter's JSON value.
fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => js_number_text(n.as_f64().unwrap_or(f64::NAN)),
        Value::Array(items) => items.iter().map(value_text).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
        other => other.to_string(),
    }
}

/// A whole number as a JSON integer, as JS's `JSON.stringify` writes it.
pub fn js_value(v: f64) -> Value {
    if v.fract() == 0.0 && v.abs() < 9.0e15 { Value::from(v as i64) } else { Value::from(v) }
}

/// JSON as JS's `JSON.stringify` writes it (whole floats without `.0`).
fn js_json(v: &Value) -> String {
    fn whole(v: &Value) -> Value {
        match v {
            Value::Number(n) => n.as_f64().filter(|f| n.is_f64() && f.is_finite()).map_or_else(|| v.clone(), js_value),
            Value::Array(items) => Value::Array(items.iter().map(whole).collect()),
            Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), whole(v))).collect()),
            other => other.clone(),
        }
    }
    whole(v).to_string()
}

/// A parameter's value, or `fallback` when it is missing or null (JS `p.x ?? fallback`).
fn param<'a>(node: &'a NodeView, id: &str) -> Option<&'a Value> {
    node.params.get(id).filter(|v| !v.is_null())
}

/// The peak picker's threshold (2.5 strict to 0.5 loose) as Sensitivity 0 to 100 %.
pub fn threshold_to_sensitivity(threshold: f64) -> i64 {
    let t = if threshold.is_finite() { threshold } else { 1.5 };
    js_round(((2.5 - t) / 2.0 * 100.0).clamp(0.0, 100.0)) as i64
}

pub fn sensitivity_to_threshold(pct: f64) -> f64 {
    let s = if pct.is_nan() { 0.0 } else { pct.clamp(0.0, 100.0) };
    js_number(&fixed(2.5 - s / 100.0 * 2.0, 2))
}

/// A socket type's colour (`#rrggbb`).
pub fn socket_colour(socket_type: &str) -> &'static str {
    match socket_type {
        "audio" => "#62d6cf",
        "spectrogram" => "#9c9cfc",
        "curve" => "#f1ad67",
        "events" => "#77bdfa",
        "timing" => "#e28dd1",
        "range" => "#69d995",
        "number" | "integer" | "bool" | "enum" => "#c4c4c4",
        "any" => "#ffffff",
        _ => "#a3a3a3",
    }
}

fn has_sparkline(node: &NodeView) -> bool {
    matches!(&node.summary, Some(NodeSummaryView::Curve { sparkline, .. }) if !sparkline.is_empty())
}

/// Where a block's socket rows start below its top.
pub fn socket_top(node: &NodeView) -> f64 {
    NODE_HEADER_H + if has_sparkline(node) { 30.0 } else { 20.0 }
}

pub fn node_height(node: &NodeView) -> f64 {
    let rows = node.inputs.len().max(node.outputs.len()).max(1) as f64;
    socket_top(node) + rows * SOCKET_ROW_H + NODE_PAD_BOTTOM
}

/// A socket's centre, with the block drawn at `at` (`inputSocketPos` / `outputSocketPos`; an
/// unknown socket is the first row).
pub fn socket_pos(node: &NodeView, socket: &str, output: bool, at: (f64, f64)) -> (f64, f64) {
    let sockets = if output { &node.outputs } else { &node.inputs };
    let row = sockets.iter().position(|s| s.id == socket).unwrap_or(0) as f64;
    (at.0 + if output { NODE_WIDTH } else { 0.0 }, at.1 + socket_top(node) + row * SOCKET_ROW_H + SOCKET_ROW_H * 0.5)
}

/// `linkPath`: a wire's cubic from `from` to `to` (start, two controls, end).
pub fn link_path(from: (f64, f64), to: (f64, f64)) -> [(f64, f64); 4] {
    let span = ((to.0 - from.0).abs() * 0.5).max(48.0);
    [from, (from.0 + span, from.1), (to.0 - span, to.1), to]
}

/// `fitViewBox`: the patchbay's view around every block (x, y, width, height).
pub fn fit_view_box(nodes: &[NodeView]) -> (f64, f64, f64, f64) {
    if nodes.is_empty() {
        return (-60.0, -60.0, 960.0, 420.0);
    }
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for n in nodes {
        min_x = min_x.min(n.x);
        min_y = min_y.min(n.y);
        max_x = max_x.max(n.x + NODE_WIDTH);
        max_y = max_y.max(n.y + node_height(n));
    }
    let pad = 60.0;
    (min_x - pad, min_y - pad, (max_x - min_x + pad * 2.0).max(540.0), (max_y - min_y + pad * 2.0).max(280.0))
}

pub fn format_hz(v: f64) -> String {
    if !v.is_finite() {
        String::new()
    } else if v >= 1000.0 {
        format!("{}k", js_number_text(js_number(&fixed(v / 1000.0, 1))))
    } else {
        js_number_text(js_round(v))
    }
}

/// The line under a block's title (`nodeSubtitle`).
pub fn node_subtitle(node: &NodeView, slots: &[SlotView]) -> String {
    let num = |id: &str, fallback: f64| param(node, id).map_or(fallback, value_number);
    let text = |id: &str, fallback: &str| param(node, id).map_or_else(|| fallback.to_string(), value_text);
    match node.type_id.as_str() {
        "input.file" => {
            let raw = text("path", "");
            let raw = raw.trim();
            if raw.is_empty() {
                return "No file picked".into();
            }
            raw.rsplit(['/', '\\']).next().filter(|s| !s.is_empty()).unwrap_or(raw).to_string()
        }
        "onset.flux" => format!("{}–{} Hz", format_hz(num("loHz", 30.0)), format_hz(num("hiHz", 120.0))),
        "audio.filter" => format!("{} · {}–{} Hz", text("mode", "bandpass"), format_hz(num("loHz", 80.0)), format_hz(num("hiHz", 5000.0))),
        "events.peaks" => format!("Sens {}% · {} ms", threshold_to_sensitivity(num("threshold", 1.5)), js_number_text(js_round(num("minGapMs", 60.0)))),
        "events.snap" => {
            let divisors = match node.params.get("divisors") {
                Some(Value::Array(items)) => items.iter().map(|d| format!("1/{}", value_text(d))).collect::<Vec<_>>().join(", "),
                _ => "1/4".into(),
            };
            if divisors.is_empty() { "No grid".into() } else { divisors }
        }
        "spectral.hpss" if node.muted => "Bypassed (Off)".into(),
        "spectral.hpss" => format!("Keep {}", text("keep", "percussive")),
        "output.lane" => {
            let slot = text("slot", "default");
            match slots.iter().find(|s| s.slot == slot).and_then(|s| s.bound_lane_name.as_deref()).filter(|n| !n.is_empty()) {
                Some(lane) => format!("{slot} → {lane}"),
                None => format!("{slot} (unbound)"),
            }
        }
        _ => node_meta(&node.type_id).title,
    }
}

/// The badge at a block's top right (`nodeBadgeText`).
pub fn node_badge_text(node: &NodeView) -> String {
    if node.muted {
        return "OFF".into();
    }
    match &node.summary {
        Some(NodeSummaryView::Events { count }) => format!("{count} hits"),
        Some(NodeSummaryView::Audio { duration_ms, .. }) => format!("{}s", fixed(duration_ms / 1000.0, 1)),
        Some(NodeSummaryView::Timing { lines }) => format!("{lines} bpm"),
        Some(NodeSummaryView::Spectrogram { frames, .. }) => format!("{frames}f"),
        _ => String::new(),
    }
}

/// `sparklinePoints`: a curve's points in a `width` by `height` box.
pub fn sparkline_points(values: &[f64], width: f64, height: f64, pad_y: f64) -> Vec<(f64, f64)> {
    let finite = values.iter().copied().filter(|v| v.is_finite());
    let (min, max) = finite.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| (lo.min(v), hi.max(v)));
    if !min.is_finite() || !max.is_finite() {
        return Vec::new();
    }
    let span = if max > min { max - min } else { 1.0 };
    let usable = (height - pad_y * 2.0).max(4.0);
    let denom = (values.len().max(2) - 1) as f64;
    values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let v = if v.is_finite() { *v } else { min };
            let norm = if max > min { (v - min) / span } else { 0.5 };
            (i as f64 / denom * width, pad_y + (1.0 - norm) * usable)
        })
        .collect()
}

/// `localeCompare` for block ids: punctuation, then digits, then letters, case only breaking ties
/// (lower first). shortcut: ids are ASCII; a non-ASCII id would need ICU's full ordering.
fn locale_compare(a: &str, b: &str) -> Ordering {
    let class = |c: char| match c {
        c if c.is_ascii_digit() => 1,
        c if c.is_alphabetic() => 2,
        _ => 0,
    };
    let key = |s: &str| s.chars().map(|c| (class(c), c.to_ascii_lowercase())).collect::<Vec<_>>();
    key(a).cmp(&key(b)).then_with(|| {
        let case = |s: &str| s.chars().map(|c| c.is_uppercase()).collect::<Vec<_>>();
        case(a).cmp(&case(b))
    })
}

/// `autoLayoutNodes`: each block in the column of its longest path from a source, top to bottom.
pub fn auto_layout(nodes: &[NodeView], links: &[LinkView]) -> Vec<NodePositionInput> {
    let mut depth: std::collections::HashMap<&str, usize> = nodes.iter().map(|n| (n.id.as_str(), 0)).collect();
    for _ in 0..nodes.len() {
        let mut changed = false;
        for l in links {
            let next = depth.get(l.from_node.as_str()).copied().unwrap_or(0) + 1;
            if next > depth.get(l.to_node.as_str()).copied().unwrap_or(0) {
                depth.insert(&l.to_node, next);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    let mut columns: std::collections::BTreeMap<usize, Vec<&NodeView>> = Default::default();
    for n in nodes {
        columns.entry(depth.get(n.id.as_str()).copied().unwrap_or(0)).or_default().push(n);
    }
    let mut positions = Vec::new();
    for (column, mut group) in columns {
        group.sort_by(|a, b| a.y.total_cmp(&b.y).then_with(|| locale_compare(&a.id, &b.id)));
        let mut y = 24.0;
        for n in group {
            positions.push(NodePositionInput { id: n.id.clone(), x: 24.0 + column as f64 * 250.0, y });
            y += node_height(n) + 28.0;
        }
    }
    positions
}

/// One peak picker as Simple Flow shows it.
pub struct Detector<'a> {
    pub peaks: &'a NodeView,
    pub flux: Option<&'a NodeView>,
    pub curve_source: Option<&'a NodeView>,
    pub bleed: Option<&'a NodeView>,
    pub title: &'static str,
    /// `kick`, `clap` or `hat`.
    pub accent: &'static str,
    pub sensitivity: i64,
    pub min_gap_ms: f64,
    pub found: Option<usize>,
}

/// The graph as Simple Flow's four columns (`extractSimpleFlowModel`).
pub struct Flow<'a> {
    #[cfg_attr(not(test), expect(dead_code, reason = "the JS model has it; Simple Flow reads is_stem and file"))]
    pub source: Option<&'a NodeView>,
    pub is_stem: bool,
    pub file: Option<&'a NodeView>,
    pub hpss: Option<&'a NodeView>,
    pub detectors: Vec<Detector<'a>>,
    pub snap: Option<&'a NodeView>,
    /// Each slot with its hit count: the run's checked proposals, else its output block's.
    pub slots: Vec<(&'a SlotView, Option<usize>)>,
}

fn contains_ci(text: &str, words: &[&str]) -> bool {
    let lower = text.to_lowercase();
    words.iter().any(|w| lower.contains(w))
}

pub fn simple_flow(view: &NodeGraphView) -> Flow<'_> {
    let nodes = &view.nodes;
    let by_id = |id: &str| nodes.iter().find(|n| n.id == id);
    let of_type = |t: &str| nodes.iter().find(|n| n.type_id == t);
    // Breadth-first along the links, upstream or downstream, to the first block of a wanted type.
    let search = |start: &str, upstream: bool, types: &[&str]| -> Option<&NodeView> {
        let mut visited = std::collections::HashSet::new();
        let mut queue = std::collections::VecDeque::from([start.to_string()]);
        while let Some(current) = queue.pop_front() {
            for l in &view.links {
                let (here, there) = if upstream { (&l.to_node, &l.from_node) } else { (&l.from_node, &l.to_node) };
                if *here != current || !visited.insert(there.clone()) {
                    continue;
                }
                let Some(node) = by_id(there) else { continue };
                if types.contains(&node.type_id.as_str()) {
                    return Some(node);
                }
                queue.push_back(node.id.clone());
            }
        }
        None
    };
    let song = of_type("input.song");
    let file = of_type("input.file");
    let detectors = nodes
        .iter()
        .filter(|n| n.type_id == "events.peaks")
        .map(|peaks| {
            let flux = search(&peaks.id, true, &["onset.flux"]);
            let tag = param(peaks, "tag").map_or_else(|| peaks.id.clone(), value_text);
            let snare = contains_ci(&tag, &["snare", "clap"]) || contains_ci(&peaks.id, &["snare"]);
            let hat = contains_ci(&tag, &["hat", "cymbal", "hihat"]) || contains_ci(&peaks.id, &["hat"]);
            Detector {
                peaks,
                flux,
                curve_source: flux.or_else(|| search(&peaks.id, true, &["curve.math"])),
                bleed: search(&peaks.id, false, &["events.condition"]),
                title: if snare { "Snare / Clap Detector" } else if hat { "Hi-Hat Detector" } else { "Kick Detector" },
                accent: if snare { "clap" } else if hat { "hat" } else { "kick" },
                sensitivity: threshold_to_sensitivity(param(peaks, "threshold").map_or(1.5, value_number)),
                min_gap_ms: param(peaks, "minGapMs").map_or(60.0, value_number),
                found: match peaks.summary {
                    Some(NodeSummaryView::Events { count }) => Some(count),
                    _ => None,
                },
            }
        })
        .collect();
    let checked = |slot: &str| view.batch.as_ref().map(|b| b.proposals.iter().filter(|p| p.checked && p.slot == slot).count()).filter(|n| *n > 0);
    let slots = view
        .slots
        .iter()
        .map(|s| {
            let out = nodes.iter().find(|n| n.type_id == "output.lane" && param(n, "slot").map_or_else(String::new, value_text) == s.slot);
            let raw = out.and_then(|n| match n.summary {
                Some(NodeSummaryView::Events { count }) => Some(count),
                _ => None,
            });
            (s, checked(&s.slot).or(raw))
        })
        .collect();
    Flow { source: file.or(song), is_stem: file.is_some() && song.is_none(), file, hpss: of_type("spectral.hpss"), detectors, snap: of_type("events.snap"), slots }
}

/// The text a parameter's field shows (`formatParamValue`).
pub fn format_param_value(socket_type: &str, default: &Value, value: Option<&Value>) -> String {
    let shown = value.filter(|v| !v.is_null()).or(Some(default).filter(|d| !d.is_null()));
    if socket_type == "number" || socket_type == "integer" {
        return shown.map_or_else(|| "0".into(), value_text);
    }
    // Only the value itself shows bare; a default string is written as JSON, as the JS does.
    match (value, shown) {
        (Some(Value::String(s)), _) => s.clone(),
        (_, Some(v)) => js_json(v),
        (_, None) => "\"\"".into(),
    }
}

/// A parameter field's text as the value `set_param` takes (`parseParamInput`).
pub fn parse_param_input(socket_type: &str, default: &Value, raw: &str, checked: bool) -> Result<Value, &'static str> {
    match socket_type {
        "bool" => Ok(Value::Bool(checked)),
        "enum" => Ok(Value::String(raw.to_string())),
        "integer" => {
            let n = js_number(raw);
            if n.is_finite() && n.fract() == 0.0 { Ok(js_value(n)) } else { Err("Expected whole number") }
        }
        "number" => {
            let text = raw.trim();
            if text == "null" && default.is_null() {
                return Ok(Value::Null);
            }
            let n = js_number(text);
            if n.is_finite() { Ok(js_value(n)) } else { Err("Expected finite number") }
        }
        _ => Ok(serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_string()))),
    }
}

/// What the viewer shows between `start_ms` and `end_ms` (`visibleViewerOverlay`).
#[derive(Debug, PartialEq)]
pub enum Overlay {
    /// The curve's points.
    Curve(Vec<(f64, f64)>),
    /// Each hit's x and strength.
    Events(Vec<(f64, f64)>),
}

pub fn visible_viewer_overlay(viewer: Option<&ViewerOverlay>, start_ms: f64, end_ms: f64, x_of: impl Fn(f64) -> f64, top: f64, height: f64) -> Option<Overlay> {
    if height <= 2.0 {
        return None;
    }
    match viewer? {
        ViewerOverlay::Curve { start_ms: from, hop_ms, sample_step, min, max, values } => {
            if values.is_empty() || hop_ms.is_nan() || *hop_ms <= 0.0 {
                return None;
            }
            let step = (*sample_step).max(1) as f64 * hop_ms;
            let span = if max > min { max - min } else { 1.0 };
            let first = (((start_ms - from) / step).floor() - 1.0).max(0.0);
            let last = (((end_ms - from) / step).ceil() + 1.0).min(values.len() as f64 - 1.0);
            let mut points = Vec::new();
            let mut i = first;
            while i <= last {
                let v = values[i as usize];
                if v.is_finite() {
                    let norm = if max > min { (v - min) / span } else { 0.5 };
                    points.push((x_of(from + i * step), top + (1.0 - norm.clamp(0.0, 1.0)) * height));
                }
                i += 1.0;
            }
            Some(Overlay::Curve(points))
        }
        ViewerOverlay::Events { times_ms, strengths } => Some(Overlay::Events(
            times_ms.iter().enumerate().filter(|(_, t)| **t >= start_ms - 20.0 && **t <= end_ms + 20.0).map(|(i, t)| (x_of(*t), strengths.get(i).copied().unwrap_or(1.0))).collect(),
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_application::node_graph::{BatchCountsView, BatchView, ProposalView};
    use dawsu_application::{Application, NodeGraphAction};

    /// The views the recorded cases were taken on: each starter graph as the backend builds it,
    /// the classic one with run results set on some blocks, and blocks tied in height for the
    /// auto-arrange order.
    fn views() -> Vec<(String, NodeGraphView)> {
        let scratch = dawsu_test_support::Scratch::new("node-graph");
        let mut app = Application::with_data_root(scratch.path("data"));
        let mut out = Vec::new();
        for (name, _) in RECIPE_OPTIONS {
            app.node_graph_action(NodeGraphAction::LoadPreset { name: name.into() }).unwrap();
            out.push((name.to_string(), app.node_graph_view()));
        }
        let mut run = out[0].1.clone();
        for (i, node) in run.nodes.iter_mut().enumerate() {
            node.summary = match node.type_id.as_str() {
                "onset.flux" => Some(NodeSummaryView::Curve { sparkline: vec![0.0, 1.0, 0.25, 0.75], min: 0.0, max: 1.0 }),
                "events.peaks" | "output.lane" => Some(NodeSummaryView::Events { count: 10 + i }),
                "input.song" => Some(NodeSummaryView::Audio { duration_ms: 61_250.0, channels: 2 }),
                "spectral.stft" => Some(NodeSummaryView::Spectrogram { frames: 300, bins: 512 }),
                "input.timing" => Some(NodeSummaryView::Timing { lines: 3 }),
                _ => None,
            };
            node.muted = node.type_id == "spectral.hpss";
        }
        let proposals: Vec<ProposalView> = run
            .slots
            .iter()
            .enumerate()
            .flat_map(|(i, s)| {
                [true, i % 2 == 0, false].into_iter().enumerate().map(move |(k, checked)| ProposalView {
                    id: format!("{}-{k}", s.slot),
                    slot: s.slot.clone(),
                    lane_key: String::new(),
                    lane_name: String::new(),
                    time_ms: 1000.0 * k as f64,
                    strength: 0.5,
                    checked,
                })
            })
            .collect();
        let checked = proposals.iter().filter(|p| p.checked).count();
        run.batch = Some(BatchView { batch_id: "b".into(), graph_name: "run".into(), stale: false, stale_reason: None, counts: BatchCountsView { total: proposals.len(), checked }, proposals });
        out.push(("classic-run".into(), run));
        let mut ties = out[0].1.clone();
        let first = ties.nodes[0].clone();
        ties.nodes = ["b_1", "B2", "a10", "a9", "_x", "a9b"].iter().map(|id| NodeView { id: id.to_string(), y: 0.0, ..first.clone() }).collect();
        ties.links = Vec::new();
        out.push(("ties".into(), ties));
        out
    }

    fn f(v: &Value) -> f64 {
        v.as_f64().unwrap_or(f64::NAN)
    }

    /// Every number as a float (JS wrote `2.0` back as `2`).
    fn numbers(v: &Value) -> Value {
        match v {
            Value::Number(n) => Value::from(n.as_f64().unwrap()),
            Value::Array(items) => Value::Array(items.iter().map(numbers).collect()),
            Value::Object(map) => Value::Object(map.iter().map(|(k, v)| (k.clone(), numbers(v))).collect()),
            other => other.clone(),
        }
    }

    fn id(n: Option<&NodeView>) -> Value {
        n.map_or(Value::Null, |n| Value::from(n.id.clone()))
    }

    #[test]
    fn the_node_graph_helpers_equal_the_recorded_js() {
        let views = views();
        if let Ok(path) = std::env::var("DAWSU_NG_DUMP") {
            let map: serde_json::Map<String, Value> = views.iter().map(|(name, view)| (name.clone(), serde_json::to_value(view).unwrap())).collect();
            std::fs::write(path, Value::Object(map).to_string()).unwrap();
            return;
        }
        let c = numbers(&serde_json::from_str(include_str!("cases/node-graph.json")).unwrap());
        for (name, view) in &views {
            assert_eq!(numbers(&serde_json::to_value(view).unwrap()), c["views"][name], "{name}: the backend's view changed since the recording; record again");
            let r = &c["results"][name];
            for (node, x) in view.nodes.iter().zip(r["nodes"].as_array().unwrap()) {
                assert_eq!(node_height(node), f(&x["height"]), "{name} {}", node.id);
                assert_eq!(node_subtitle(node, &view.slots), x["subtitle"], "{name} {}", node.id);
                assert_eq!(node_badge_text(node), x["badge"], "{name} {}", node.id);
                let at = (node.x, node.y);
                let ins: Vec<Value> = node.inputs.iter().map(|s| s.id.as_str()).chain(["missing"]).map(|s| { let p = socket_pos(node, s, false, at); serde_json::json!([p.0, p.1]) }).collect();
                let outs: Vec<Value> = node.outputs.iter().map(|s| s.id.as_str()).chain(["missing"]).map(|s| { let p = socket_pos(node, s, true, (at.0 + 5.0, at.1 - 3.0)); serde_json::json!([p.0, p.1]) }).collect();
                assert_eq!(numbers(&Value::from(ins)), x["inputs"], "{name} {}", node.id);
                assert_eq!(numbers(&Value::from(outs)), x["outputs"], "{name} {}", node.id);
            }
            let (bx, by, bw, bh) = fit_view_box(&view.nodes);
            assert_eq!(numbers(&serde_json::json!({"x": bx, "y": by, "w": bw, "h": bh})), r["fit"], "{name}");
            let layout: Vec<Value> = auto_layout(&view.nodes, &view.links).iter().map(|p| serde_json::json!({"id": p.id, "x": p.x, "y": p.y})).collect();
            assert_eq!(numbers(&Value::from(layout)), r["layout"], "{name}");
            for (l, x) in view.links.iter().zip(r["links"].as_array().unwrap()) {
                let from = view.nodes.iter().find(|n| n.id == l.from_node).unwrap();
                let to = view.nodes.iter().find(|n| n.id == l.to_node).unwrap();
                let [a, b, cc, d] = link_path(socket_pos(from, &l.from_socket, true, (from.x, from.y)), socket_pos(to, &l.to_socket, false, (to.x, to.y)));
                let text = format!("M {} {} C {} {}, {} {}, {} {}", fixed(a.0, 1), fixed(a.1, 1), fixed(b.0, 1), fixed(b.1, 1), fixed(cc.0, 1), fixed(cc.1, 1), fixed(d.0, 1), fixed(d.1, 1));
                assert_eq!(text, x.as_str().unwrap(), "{name}");
            }
            let flow = simple_flow(view);
            let detectors: Vec<Value> = flow.detectors.iter().map(|d| serde_json::json!({
                "peaks": d.peaks.id, "flux": id(d.flux), "curveSource": id(d.curve_source), "bleed": id(d.bleed),
                "title": d.title, "accent": d.accent, "sensitivity": d.sensitivity, "minGapMs": d.min_gap_ms, "foundCount": d.found,
            })).collect();
            let slots: Vec<Value> = flow.slots.iter().map(|(s, n)| serde_json::json!({"slot": s.slot, "hitCount": n})).collect();
            let got = serde_json::json!({
                "sourceNode": id(flow.source), "isStem": flow.is_stem, "fileNode": id(flow.file), "hpssNode": id(flow.hpss),
                "snapNode": id(flow.snap), "detectors": detectors, "slotOutputs": slots,
            });
            assert_eq!(numbers(&got), r["flow"], "{name}");
            for t in view.catalog.iter().map(|t| t.type_id.as_str()).chain(["mystery.block", "input.mystery"]) {
                let m = node_meta(t);
                let params: Vec<Value> = m.params.iter().map(|p| serde_json::json!([p.id, p.label, p.control, p.advanced])).collect();
                assert_eq!(serde_json::json!([m.title, m.stage, m.description, params]), r["meta"][t], "{t}");
            }
        }
        let pure = &c["pure"];
        for x in pure["sensitivity"].as_array().unwrap() {
            assert_eq!(threshold_to_sensitivity(f(&x[0])) as f64, f(&x[1]), "{x}");
        }
        for x in pure["threshold"].as_array().unwrap() {
            assert_eq!(sensitivity_to_threshold(f(&x[0])), f(&x[1]), "{x}");
        }
        for x in pure["hz"].as_array().unwrap() {
            assert_eq!(format_hz(f(&x[0])), x[1].as_str().unwrap(), "{x}");
        }
        for x in pure["sparkline"].as_array().unwrap() {
            let values: Vec<f64> = x[0].as_array().unwrap().iter().map(f).collect();
            let text = |pts: Vec<(f64, f64)>| pts.iter().map(|(a, b)| format!("{},{}", fixed(*a, 1), fixed(*b, 1))).collect::<Vec<_>>().join(" ");
            assert_eq!(text(sparkline_points(&values, 180.0, 24.0, 3.0)), x[1].as_str().unwrap(), "{x}");
            assert_eq!(text(sparkline_points(&values, 300.0, 68.0, 8.0)), x[2].as_str().unwrap(), "{x}");
        }
        for x in pure["colour"].as_array().unwrap() {
            assert_eq!(socket_colour(x[0].as_str().unwrap()), x[1].as_str().unwrap(), "{x}");
        }
        for x in pure["parse"].as_array().unwrap() {
            let (kind, default, raw, checked) = (x[0].as_str().unwrap(), &x[1], x[2].as_str().unwrap(), x[3].as_bool().unwrap());
            let got = match parse_param_input(kind, default, raw, checked) {
                Ok(v) => serde_json::json!({"ok": true, "value": v}),
                Err(e) => serde_json::json!({"ok": false, "error": e}),
            };
            // JS has one number type.
            let got = numbers(&got);
            let same = got == x[4];
            assert!(same, "{x}: got {got}");
        }
        for x in pure["format"].as_array().unwrap() {
            let value = x[2].as_object().map(|_| &x[2]["v"]).filter(|v| !v.is_null());
            assert_eq!(format_param_value(x[0].as_str().unwrap(), &x[1], value), x[3].as_str().unwrap(), "{x}");
        }
        for x in pure["overlay"].as_array().unwrap() {
            let viewer: Option<ViewerOverlay> = serde_json::from_str(&js_json(&x[0])).ok();
            let got = match visible_viewer_overlay(viewer.as_ref(), f(&x[1]), f(&x[2]), |t| t * 0.5, 10.0, f(&x[3])) {
                Some(Overlay::Curve(points)) => serde_json::json!({"kind": "curve", "points": points.iter().map(|p| [p.0, p.1]).collect::<Vec<_>>()}),
                Some(Overlay::Events(marks)) => serde_json::json!({"kind": "events", "markers": marks.iter().map(|m| serde_json::json!({"x": m.0, "strength": m.1})).collect::<Vec<_>>()}),
                None => Value::Null,
            };
            assert_eq!(numbers(&got), x[4], "{x}");
        }
    }
}
