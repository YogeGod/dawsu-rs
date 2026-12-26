//! One corner radius (owner, 2026-12-12: the rounding was "all over the place"). Every rounded
//! rect in `apps/native/src` takes `theme::RADIUS_SMALL` (controls), `theme::RADIUS_PANEL`
//! (panels, menus, popovers, dialogs) or `theme::RADIUS_MARK` (thin data marks), never a number.
//! Shapes round on purpose use `theme::radius_round`. This test reads the source and fails on a
//! number above 0 anywhere in the radius of a painter rect, a `corner_radius(..)`, a
//! `CornerRadius::same(..)` or a `CornerRadius { .. }` field.

use std::path::{Path, PathBuf};

/// Calls whose radius argument is checked, with the argument's index.
const CALLS: [(&str, usize); 11] = [
    ("rect_filled(", 1),
    ("rect_stroke(", 1),
    (".rect(", 1),
    ("RectShape::filled(", 1),
    ("RectShape::stroke(", 1),
    ("RectShape::new(", 1),
    ("squircle(", 2),
    ("squircle_filled(", 2),
    ("squircle_stroke(", 2),
    ("corner_radius(", 0),
    ("CornerRadius::same(", 0),
];

/// The top-level arguments of the call whose `(` ends just before `start`.
fn args_of(text: &str, start: usize) -> Vec<&str> {
    let bytes = text.as_bytes();
    let (mut depth, mut cur, mut i, mut in_str) = (0usize, start, start, false);
    let mut args = Vec::new();
    while i < bytes.len() {
        let c = bytes[i];
        if in_str {
            if c == b'\\' {
                i += 2;
                continue;
            }
            in_str = c != b'"';
        } else {
            match c {
                b'"' => in_str = true,
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' if depth == 0 => {
                    args.push(&text[cur..i]);
                    return args;
                }
                b')' | b']' | b'}' => depth -= 1,
                b',' if depth == 0 => {
                    args.push(&text[cur..i]);
                    cur = i + 1;
                }
                _ => {}
            }
        }
        i += 1;
    }
    args
}

/// The first number above 0 anywhere in `arg` (`4`, `4.0`, `if small { 4.0 } else { 6.0 }`,
/// `corner + 2.0`), else `None`. Digits inside a name (`vec2`, `RADIUS_2`) or after a `.` (`x.0`)
/// do not count.
fn positive_literal(arg: &str) -> Option<f32> {
    let chars: Vec<char> = arg.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let before = i.checked_sub(1).map(|j| chars[j]);
        if !chars[i].is_ascii_digit() || before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '_') {
            i += 1;
        }
        if i + 1 < chars.len() && chars[i] == '.' && chars[i + 1].is_ascii_digit() {
            i += 1;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
        }
        let num: String = chars[start..i].iter().filter(|c| **c != '_').collect();
        if let Ok(v) = num.parse::<f32>()
            && v > 0.0
        {
            return Some(v);
        }
    }
    None
}

/// Each literal radius in `text`: (line, the literal).
fn literal_radii(text: &str) -> Vec<(usize, String)> {
    let line_of = |at: usize| text[..at].matches('\n').count() + 1;
    let mut found = Vec::new();
    for (call, index) in CALLS {
        for (at, _) in text.match_indices(call) {
            if text[..at].ends_with("fn ") {
                continue;
            }
            if let Some(arg) = args_of(text, at + call.len()).get(index)
                && positive_literal(arg).is_some()
            {
                found.push((line_of(at), arg.trim().to_string()));
            }
        }
    }
    for (at, m) in text.match_indices("CornerRadius {") {
        let body = args_of(text, at + m.len());
        for field in body {
            if let Some((name, value)) = field.split_once(':')
                && matches!(name.trim(), "nw" | "ne" | "sw" | "se")
                && positive_literal(value).is_some()
            {
                found.push((line_of(at), field.trim().to_string()));
            }
        }
    }
    found
}

pub(super) fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if entry.file_type().unwrap().is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn every_corner_radius_comes_from_the_theme() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    assert!(files.len() > 100, "the scan reads the app's source ({} files)", files.len());
    let this = Path::new(file!()).file_name().unwrap();
    let mut literal = Vec::new();
    // The Test Helper (`beta-helper` feature) is a separate debug window with its own look.
    let helper = src.join("test_helper");
    for file in files.iter().filter(|f| f.file_name() != Some(this) && !f.starts_with(&helper)) {
        let text = std::fs::read_to_string(file).unwrap();
        for (line, arg) in literal_radii(&text) {
            literal.push(format!("{}:{line}: {arg}", file.strip_prefix(&src).unwrap().display()));
        }
    }
    assert!(literal.is_empty(), "use theme::RADIUS_SMALL / RADIUS_PANEL / RADIUS_MARK, not a number:\n{}", literal.join("\n"));
}

#[test]
fn the_scan_finds_literal_radii_in_one_and_many_lines() {
    let text = "p.rect_filled(r, 4.0, c);\np.rect(\n    r,\n    6,\n    f,\n    s,\n    k,\n);\nf.corner_radius(8);\nCornerRadius::same(3);\nCornerRadius { nw: 0, ne: 5, sw: 0, se: 0 };\np.rect_filled(t, if small { 4.0 } else { 6.0 }, f);\np.rect_stroke(r, corner + 2.0, s, k);\nsquircle_filled(p, r, CornerRadius::same(7), f);\nsquircle(p, r, 9, f, s);\n";
    let found: Vec<String> = literal_radii(text).into_iter().map(|(_, a)| a).collect();
    assert_eq!(found, ["4.0", "if small { 4.0 } else { 6.0 }", "corner + 2.0", "6", "9", "CornerRadius::same(7)", "8", "3", "7", "ne: 5"]);
    let fine = "p.rect_filled(r, 0.0, c);\np.rect_filled(r, theme::RADIUS_SMALL, c);\nsquircle_filled(p, r, theme::CONTROL, c);\nCornerRadius::same(radius);\nf.corner_radius(CornerRadius { nw: r, ne: r, sw: 0, se: 0 });\nfn rect_filled(r: Rect, radius: u8) {}\np.rect_filled(r, theme::radius_round(halo), c);\np.rect_filled(r, x.0, c);\n";
    assert!(literal_radii(fine).is_empty(), "{:?}", literal_radii(fine));
}
