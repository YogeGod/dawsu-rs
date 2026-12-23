//! Lexer-aware Rust source helpers shared by architecture guardrail tests.
//!
//! Strips `#[cfg(test)]` items accurately (including mid-file helpers and struct fields) while
//! ignoring comments, string literals, raw strings, and char literals such as `'{'` / `'}'`,
//! and detects parent-gated `#[cfg(test)] mod <name>;` test files under `src/`.

use std::collections::HashSet;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Returns `(1-based original line number, line text)` for all non-test lines of `source`.
///
/// Any line completely covered by a `#[cfg(test)]` item is omitted; any partial coverage has
/// only the `#[cfg(test)]` byte span removed.
pub fn non_test_lines(source: &str) -> Vec<(usize, String)> {
    let stripped = cfg_test_item_ranges(source);
    let mut out = Vec::new();
    let mut line_start = 0usize;
    let mut range_idx = 0usize;

    for (idx, raw_line) in source.split('\n').enumerate() {
        let line_no = idx + 1;
        let line_len = raw_line.len();
        let content = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let content_end = line_start + content.len();
        let next_start = line_start + line_len + usize::from(line_start + line_len < source.len());

        // Ignore trailing empty element produced by a final newline.
        if line_start == source.len() && content.is_empty() {
            break;
        }

        while range_idx < stripped.len() && stripped[range_idx].end <= line_start {
            range_idx += 1;
        }

        let fully_covered = range_idx < stripped.len() && stripped[range_idx].start <= line_start && stripped[range_idx].end >= content_end;

        if !fully_covered {
            let mut kept = String::with_capacity(content.len());
            let mut cursor = line_start;
            let mut j = range_idx;
            while j < stripped.len() && stripped[j].start < content_end {
                let r = &stripped[j];
                if r.start > cursor {
                    kept.push_str(&source[cursor..r.start.min(content_end)]);
                }
                cursor = cursor.max(r.end.min(content_end));
                j += 1;
            }
            if cursor < content_end {
                kept.push_str(&source[cursor..content_end]);
            }
            if !(kept.trim().is_empty() && !content.trim().is_empty()) {
                out.push((line_no, kept));
            }
        }

        line_start = next_start;
    }

    out
}

/// Counts non-test lines of code in `source` (excluding `#[cfg(test)]` items).
pub fn non_test_loc(source: &str) -> usize {
    non_test_lines(source).len()
}

/// Collects production `.rs` files under `src_dir`, excluding `src/tests/**` and any sibling
/// file/directory gated by `#[cfg(test)] mod <name>;` in its parent `lib.rs`/`main.rs`/`mod.rs`.
pub fn collect_production_rs_files(src_dir: &Path) -> Vec<PathBuf> {
    let mut excluded_paths = HashSet::new();
    let mut out = Vec::new();
    walk_src_dir(src_dir, src_dir, &mut excluded_paths, &mut out);
    out.sort();
    out
}

fn walk_src_dir(root_src: &Path, dir: &Path, excluded: &mut HashSet<PathBuf>, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> =
        fs::read_dir(dir).unwrap_or_else(|e| panic!("read_dir {}: {e}", dir.display())).map(|e| e.expect("dir entry").path()).collect();
    entries.sort();

    // First pass: scan module root files (`lib.rs`, `main.rs`, `mod.rs`) for `#[cfg(test)] mod <name>;`.
    for path in &entries {
        if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && matches!(name, "lib.rs" | "main.rs" | "mod.rs")
            && path.is_file()
        {
            let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
            for mod_name in parent_gated_test_mods(&text) {
                excluded.insert(dir.join(format!("{mod_name}.rs")));
                excluded.insert(dir.join(&mod_name));
            }
        }
    }

    for path in entries {
        if excluded.contains(&path) {
            continue;
        }
        if path.is_dir() {
            if path == root_src.join("tests") {
                continue;
            }
            walk_src_dir(root_src, &path, excluded, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// `collect_production_rs_files`, minus test modules gated in a non-`mod.rs` parent
/// (`hitsound_only.rs` declaring `#[cfg(test)] mod tests;` lives in `hitsound_only/tests.rs`).
pub fn production_files(src: &Path) -> Vec<PathBuf> {
    let files = collect_production_rs_files(src);
    let mut gated = Vec::new();
    for path in &files {
        let is_mod_root = path.file_name().and_then(|n| n.to_str()).is_some_and(|n| matches!(n, "lib.rs" | "main.rs" | "mod.rs"));
        if is_mod_root {
            continue;
        }
        let child_dir = path.with_extension("");
        for name in parent_gated_test_mods(&fs::read_to_string(path).unwrap()) {
            gated.push(child_dir.join(format!("{name}.rs")));
            gated.push(child_dir.join(name));
        }
    }
    files.into_iter().filter(|p| !gated.iter().any(|g| p.starts_with(g))).collect()
}

/// Finds external module names declared under `#[cfg(test)] mod <name>;` in `source`.
pub fn parent_gated_test_mods(source: &str) -> Vec<String> {
    let mut mods = Vec::new();
    for range in cfg_test_item_ranges(source) {
        let item = &source[range];
        if let Some(name) = extract_external_mod_name(item) {
            mods.push(name);
        }
    }
    mods
}

fn extract_external_mod_name(item: &str) -> Option<String> {
    let bytes = item.as_bytes();
    let mut i = 0;
    loop {
        i = skip_ws_and_comments(bytes, i);
        if i + 1 < bytes.len() && bytes[i] == b'#' && bytes[i + 1] == b'[' {
            i = skip_bracket_group(bytes, i + 1);
            continue;
        }
        break;
    }
    let (tok, next) = read_ident(bytes, i)?;
    let mut pos = next;
    let kw = if tok == "pub" {
        pos = skip_ws_and_comments(bytes, pos);
        if pos < bytes.len() && bytes[pos] == b'(' {
            pos = skip_paren_group(bytes, pos);
        }
        pos = skip_ws_and_comments(bytes, pos);
        let (k, n) = read_ident(bytes, pos)?;
        pos = n;
        k
    } else {
        tok
    };
    if kw != "mod" {
        return None;
    }
    pos = skip_ws_and_comments(bytes, pos);
    let (name, after_name) = read_ident(bytes, pos)?;
    let after = skip_ws_and_comments(bytes, after_name);
    if after < bytes.len() && bytes[after] == b';' { Some(name.to_owned()) } else { None }
}

/// Computes merged byte ranges for all items/fields/statements annotated with `#[cfg(test)]`.
pub fn cfg_test_item_ranges(source: &str) -> Vec<Range<usize>> {
    let bytes = source.as_bytes();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        if let Some(next) = skip_non_code(bytes, i) {
            i = next;
            continue;
        }
        if bytes[i] == b'#'
            && i + 1 < bytes.len()
            && bytes[i + 1] == b'['
            && let Some(attr_end) = match_cfg_test_attr(bytes, i)
        {
            let item_end = find_annotated_item_end(bytes, attr_end);
            ranges.push(i..item_end);
            i = item_end;
            continue;
        }
        i += 1;
    }

    ranges
}

fn match_cfg_test_attr(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'#') || bytes.get(start + 1) != Some(&b'[') {
        return None;
    }
    let end = skip_bracket_group(bytes, start + 1);
    let inner = std::str::from_utf8(&bytes[start + 2..end.saturating_sub(1)]).ok()?;
    let compact: String = inner.chars().filter(|c| !c.is_whitespace()).collect();
    if compact == "cfg(test)" { Some(end) } else { None }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ItemKind {
    BlockOrSemi,
    IfExpr,
    SemiOnly,
    FieldOrExpr,
}

fn find_annotated_item_end(bytes: &[u8], after_attr: usize) -> usize {
    let mut i = after_attr;
    // Skip any stacked attributes following `#[cfg(test)]`.
    loop {
        i = skip_ws_and_comments(bytes, i);
        if i + 1 < bytes.len() && bytes[i] == b'#' && bytes[i + 1] == b'[' {
            i = skip_bracket_group(bytes, i + 1);
            continue;
        }
        break;
    }

    let kind = classify_item_kind(bytes, i);
    let mut brace_depth = 0usize;
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;
    let mut angle_depth = 0usize;

    while i < bytes.len() {
        if let Some(next) = skip_non_code(bytes, i) {
            i = next;
            continue;
        }
        match bytes[i] {
            b'(' => paren_depth += 1,
            b')' => {
                if paren_depth == 0 {
                    return i;
                }
                paren_depth -= 1;
            }
            b'[' => bracket_depth += 1,
            b']' => {
                if bracket_depth == 0 {
                    return i;
                }
                bracket_depth -= 1;
            }
            b'<' if kind == ItemKind::FieldOrExpr && brace_depth == 0 && paren_depth == 0 && bracket_depth == 0 => {
                angle_depth += 1;
            }
            b'>' if kind == ItemKind::FieldOrExpr && brace_depth == 0 && paren_depth == 0 && bracket_depth == 0 => {
                let prev = i.checked_sub(1).and_then(|p| bytes.get(p)).copied();
                if prev != Some(b'-') && prev != Some(b'=') {
                    angle_depth = angle_depth.saturating_sub(1);
                }
            }
            b'{' => brace_depth += 1,
            b'}' => {
                if brace_depth == 0 {
                    return i;
                }
                brace_depth -= 1;
                if brace_depth == 0 && paren_depth == 0 && bracket_depth == 0 {
                    if kind == ItemKind::BlockOrSemi {
                        return i + 1;
                    }
                    if kind == ItemKind::IfExpr {
                        let after = skip_ws_and_comments(bytes, i + 1);
                        if let Some(("else", _)) = read_ident(bytes, after) {
                            i = after;
                            continue;
                        }
                        return i + 1;
                    }
                }
            }
            b';' if brace_depth == 0 && paren_depth == 0 && bracket_depth == 0 => {
                return i + 1;
            }
            b',' if kind == ItemKind::FieldOrExpr && brace_depth == 0 && paren_depth == 0 && bracket_depth == 0 && angle_depth == 0 => {
                return i + 1;
            }
            _ => {}
        }
        i += 1;
    }

    bytes.len()
}

fn classify_item_kind(bytes: &[u8], start: usize) -> ItemKind {
    if bytes.get(start) == Some(&b'{') {
        return ItemKind::BlockOrSemi;
    }
    let mut pos = start;
    let Some((first, next)) = read_ident(bytes, pos) else {
        return ItemKind::FieldOrExpr;
    };
    pos = next;
    let kw = if first == "pub" {
        pos = skip_ws_and_comments(bytes, pos);
        if pos < bytes.len() && bytes[pos] == b'(' {
            pos = skip_paren_group(bytes, pos);
        }
        pos = skip_ws_and_comments(bytes, pos);
        let Some((k, n)) = read_ident(bytes, pos) else {
            return ItemKind::FieldOrExpr;
        };
        pos = n;
        k
    } else {
        first
    };

    // Handle `const fn` / `async fn` / `unsafe fn` / `extern "C" fn` vs `const X: ...;`.
    if kw == "const" {
        let after = skip_ws_and_comments(bytes, pos);
        if let Some((next_kw, _)) = read_ident(bytes, after)
            && matches!(next_kw, "fn" | "unsafe" | "extern")
        {
            return ItemKind::BlockOrSemi;
        }
        return ItemKind::SemiOnly;
    }

    match kw {
        "if" => ItemKind::IfExpr,
        "use" | "type" | "static" => ItemKind::SemiOnly,
        "mod" | "fn" | "async" | "unsafe" | "extern" | "impl" | "struct" | "enum" | "trait" | "union" | "macro_rules" | "while" | "for" | "loop" | "match" => {
            ItemKind::BlockOrSemi
        }
        _ => ItemKind::FieldOrExpr,
    }
}

fn read_ident(bytes: &[u8], start: usize) -> Option<(&str, usize)> {
    let first = *bytes.get(start)?;
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return None;
    }
    let mut end = start + 1;
    while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
        end += 1;
    }
    std::str::from_utf8(&bytes[start..end]).ok().map(|s| (s, end))
}

fn skip_ws_and_comments(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() {
        if bytes[i].is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if let Some(next) = skip_comment(bytes, i) {
            i = next;
            continue;
        }
        break;
    }
    i
}

fn skip_bracket_group(bytes: &[u8], start: usize) -> usize {
    debug_assert_eq!(bytes[start], b'[');
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        if let Some(next) = skip_non_code(bytes, i) {
            i = next;
            continue;
        }
        match bytes[i] {
            b'[' => depth += 1,
            b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

fn skip_paren_group(bytes: &[u8], start: usize) -> usize {
    debug_assert_eq!(bytes[start], b'(');
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        if let Some(next) = skip_non_code(bytes, i) {
            i = next;
            continue;
        }
        match bytes[i] {
            b'(' => depth += 1,
            b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

/// If `i` begins a comment, string literal, raw string literal, or char literal, returns the
/// byte offset immediately past it.
fn skip_non_code(bytes: &[u8], i: usize) -> Option<usize> {
    if let Some(next) = skip_comment(bytes, i) {
        return Some(next);
    }
    if let Some(next) = skip_raw_string(bytes, i) {
        return Some(next);
    }
    if bytes[i] == b'"' {
        return Some(skip_quoted_string(bytes, i));
    }
    if bytes[i] == b'\'' {
        return skip_char_literal(bytes, i);
    }
    None
}

fn skip_comment(bytes: &[u8], i: usize) -> Option<usize> {
    if i + 1 >= bytes.len() || bytes[i] != b'/' {
        return None;
    }
    if bytes[i + 1] == b'/' {
        let mut j = i + 2;
        while j < bytes.len() && bytes[j] != b'\n' {
            j += 1;
        }
        return Some(j);
    }
    if bytes[i + 1] == b'*' {
        let mut depth = 1usize;
        let mut j = i + 2;
        while j + 1 < bytes.len() && depth > 0 {
            if bytes[j] == b'/' && bytes[j + 1] == b'*' {
                depth += 1;
                j += 2;
            } else if bytes[j] == b'*' && bytes[j + 1] == b'/' {
                depth -= 1;
                j += 2;
            } else {
                j += 1;
            }
        }
        return Some(j.min(bytes.len()));
    }
    None
}

fn skip_quoted_string(bytes: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    bytes.len()
}

fn skip_raw_string(bytes: &[u8], start: usize) -> Option<usize> {
    // Match `r"..."`, `r#"..."#`, `br#"..."#`, `cr#"..."#` only when not part of an identifier.
    if start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
        return None;
    }
    let mut i = start;
    if matches!(bytes[i], b'b' | b'c') && bytes.get(i + 1) == Some(&b'r') {
        i += 1;
    }
    if bytes.get(i) != Some(&b'r') {
        return None;
    }
    i += 1;
    let mut hashes = 0usize;
    while i < bytes.len() && bytes[i] == b'#' {
        hashes += 1;
        i += 1;
    }
    if bytes.get(i) != Some(&b'"') {
        return None;
    }
    i += 1;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let mut matched = 0usize;
            while matched < hashes && bytes.get(i + 1 + matched) == Some(&b'#') {
                matched += 1;
            }
            if matched == hashes {
                return Some(i + 1 + hashes);
            }
        }
        i += 1;
    }
    Some(bytes.len())
}

fn skip_char_literal(bytes: &[u8], start: usize) -> Option<usize> {
    // Distinguish char/byte literals (`'{'`, `'\\'`, `'\''`, `'\u{7b}'`) from lifetimes (`'a`).
    let rest = bytes.get(start + 1..)?;
    if rest.is_empty() {
        return None;
    }
    if rest[0] == b'\\' {
        if start + 2 >= bytes.len() {
            return None;
        }
        // Skip the backslash and the immediately escaped byte unconditionally so `'\\'` and `'\''`
        // cannot mis-parse the escaped char or skip past the closing `'`.
        let mut i = start + 3;
        while i < bytes.len() && bytes[i] != b'\n' {
            if bytes[i] == b'\'' {
                return Some(i + 1);
            }
            i += 1;
        }
        return None;
    }
    // Single UTF-8 scalar value immediately followed by `'`.
    let tail = std::str::from_utf8(rest).ok()?;
    let ch = tail.chars().next()?;
    let after = start + 1 + ch.len_utf8();
    if bytes.get(after) == Some(&b'\'') { Some(after + 1) } else { None }
}

/// Extracts all production dependency crate names from a `Cargo.toml` string, covering
/// `[dependencies]`, `[target.<cfg>.dependencies]`, `[dependencies.<name>]`, and
/// `[target.<cfg>.dependencies.<name>]` (excluding dev-dependencies and build-dependencies).
pub fn cargo_production_dependencies(manifest_text: &str) -> Vec<String> {
    let mut deps = Vec::new();
    let mut in_prod_deps_table = false;

    for raw_line in manifest_text.lines() {
        let line = raw_line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let header = line[1..line.len() - 1].trim();
            in_prod_deps_table = false;

            if header == "dependencies" {
                in_prod_deps_table = true;
            } else if let Some(rest) = header.strip_prefix("dependencies.") {
                if let Some(name) = rest.split('.').next().map(str::trim)
                    && !name.is_empty()
                {
                    deps.push(name.trim_matches('"').to_owned());
                }
            } else if header.starts_with("target.") {
                if header.ends_with(".dependencies") {
                    in_prod_deps_table = true;
                } else if let Some(idx) = header.find(".dependencies.") {
                    let rest = &header[idx + ".dependencies.".len()..];
                    if let Some(name) = rest.split('.').next().map(str::trim)
                        && !name.is_empty()
                    {
                        deps.push(name.trim_matches('"').to_owned());
                    }
                }
            }
            continue;
        }

        if in_prod_deps_table && let Some((key, _)) = line.split_once('=') {
            let name = key.trim().trim_matches('"');
            if !name.is_empty() {
                deps.push(name.to_owned());
            }
        }
    }

    deps.sort();
    deps.dedup();
    deps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_mid_file_cfg_test_helpers_and_fields_preserving_line_numbers() {
        let src = "\
struct App {
    pub(crate) a: usize,
    #[cfg(test)]
    hold: Option<Vec<(usize, usize)>>,
    pub(crate) b: usize,
}

#[cfg(test)]
pub fn helper<'a>(s: &'a str) -> char {
    let _open = '{';
    let _close = '}';
    let _raw = r#\" } not end of block \"#;
    /* nested /* } comment */ } */
    let _ = s;
    '}'
}

pub fn live_code<'a>(s: &'a str) -> &'a str {
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn works() {
        let _ = \"}\";
    }
}
";
        let lines = non_test_lines(src);
        let texts: Vec<&str> = lines.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(
            texts,
            vec![
                "struct App {",
                "    pub(crate) a: usize,",
                "    pub(crate) b: usize,",
                "}",
                "",
                "",
                "pub fn live_code<'a>(s: &'a str) -> &'a str {",
                "    s",
                "}",
                "",
            ]
        );
        // Verify line number of `pub fn live_code` is preserved verbatim (line 18).
        let live_line = lines.iter().find(|(_, t)| t.contains("pub fn live_code")).unwrap();
        assert_eq!(live_line.0, 18);
    }

    #[test]
    fn handles_cfg_test_use_with_braces_and_external_mod() {
        let src = "\
#[cfg(test)]
use std::collections::{HashMap, HashSet};
#[cfg(test)]
pub(crate) mod smoke_tests;

pub fn keep() {}
";
        assert_eq!(parent_gated_test_mods(src), vec!["smoke_tests"]);
        let lines = non_test_lines(src);
        assert!(lines.iter().any(|(_, t)| t == "pub fn keep() {}"));
        assert!(!lines.iter().any(|(_, t)| t.contains("HashMap")));
        assert!(!lines.iter().any(|(_, t)| t.contains("smoke_tests")));
    }

    #[test]
    fn ignores_cfg_test_inside_comments_and_raw_strings() {
        let src = "\
// #[cfg(test)]
pub fn a() {
    let _s = r#\"#[cfg(test)] fn fake() {}\"#;
}
";
        assert_eq!(non_test_loc(src), 4);
    }

    #[test]
    fn strips_cfg_test_blocks_and_control_flow_without_swallowing_production_code() {
        let src = "\
pub fn run(flag: bool) -> i32 {
    #[cfg(test)]
    {
        let _x = 1;
    }
    #[cfg(not(test))]
    {
        let _prod = 2;
    }
    #[cfg(test)]
    if flag {
        let _a = 3;
    } else {
        let _b = 4;
    }
    #[cfg(test)]
    while false {
        break;
    }
    42
}
";
        let lines = non_test_lines(src);
        let texts: Vec<&str> = lines.iter().map(|(_, t)| t.as_str()).collect();
        assert!(texts.iter().any(|l| l.contains("let _prod = 2;")));
        assert!(texts.iter().any(|l| l.trim() == "42"));
        assert!(!texts.iter().any(|l| l.contains("_x") || l.contains("_a") || l.contains("_b") || l.contains("break")));
    }

    #[test]
    fn handles_escaped_backslash_and_quote_char_and_byte_literals_before_braces() {
        let src = "\
#[cfg(test)]
fn escaped_chars(c: char, b: u8) -> bool {
    let a = '\\\\'; let b1 = '}';
    let q = '\\''; let b2 = '}';
    let ba = b'\\\\'; let bb1 = b'}';
    let bq = b'\\''; let bb2 = b'{';
    matches!(c, '\\'' | '}') || matches!(b, b'\\\\' | b'}') || a == b1 || q == b2 || ba == bb1 || bq == bb2
}

pub fn after_escaped() {}
";
        let lines = non_test_lines(src);
        assert!(lines.iter().any(|(_, t)| t == "pub fn after_escaped() {}"));
        assert!(!lines.iter().any(|(_, t)| t.contains("escaped_chars") || t.contains("matches!")));
    }

    #[test]
    fn cargo_production_dependencies_parses_tables_targets_and_subtables() {
        let manifest = r#"
[package]
name = "example"

[dependencies]
serde = "1"
dawsu-foundation = { path = "../dawsu-foundation" }

[dependencies.foo-bar]
version = "0.1"

[target.'cfg(windows)'.dependencies]
windows = "0.62"

[target.'cfg(unix)'.dependencies.libc]
version = "0.2"

[dev-dependencies]
dawsu-test-support = { path = "../dawsu-test-support" }

[target.'cfg(windows)'.dev-dependencies]
ignored-dev = "1"
"#;
        assert_eq!(cargo_production_dependencies(manifest), vec!["dawsu-foundation", "foo-bar", "libc", "serde", "windows"]);
    }
}
