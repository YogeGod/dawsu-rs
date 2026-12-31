//! Lexer-aware Rust source helpers shared by architecture guardrail tests.
//!
//! Strips `#[cfg(test)]` items accurately (including mid-file helpers and struct fields) while
//! ignoring comments, string literals, raw strings, and char literals such as `'{'` / `'}'`.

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

/// Fails when a `.rs` file below `dir`, its tests included, has one of `banned` in a line that is not a comment.
pub fn assert_no_reference_to(banned: &[&str], dir: &Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            assert_no_reference_to(banned, &path);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let text = fs::read_to_string(&path).unwrap();
            for (idx, line) in text.lines().enumerate().filter(|(_, line)| !line.trim_start().starts_with("//")) {
                for word in banned {
                    assert!(!line.contains(word), "{}:{}: forbidden reference `{word}`: {line}", path.display(), idx + 1);
                }
            }
        }
    }
}

/// Counts non-test lines of code in `source` (excluding `#[cfg(test)]` items).
pub fn non_test_loc(source: &str) -> usize {
    non_test_lines(source).len()
}

// Keep the architecture guard next to the other workspace checks while using this module's private lexer.
#[cfg(test)]
#[path = "../../../tests/architecture/unit_layout.rs"]
mod unit_layout;

/// Every Rust file under a package's src directory is production code. Test modules use
/// explicit paths outside src, so their module names must never hide a source file.
pub fn production_files(src: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in fs::read_dir(src).unwrap_or_else(|e| panic!("read_dir {}: {e}", src.display())) {
        let entry = entry.unwrap();
        let kind = entry.file_type().unwrap();
        let path = entry.path();
        if kind.is_dir() {
            out.extend(production_files(&path));
        } else if kind.is_file() && path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    out.sort();
    out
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
    let (kw, pos) = read_keyword_after_visibility(bytes, skip_attributes(bytes, 0))?;
    if kw != "mod" {
        return None;
    }
    let (name, after_name) = read_ident(bytes, skip_ws_and_comments(bytes, pos))?;
    let after = skip_ws_and_comments(bytes, after_name);
    if after < bytes.len() && bytes[after] == b';' { Some(name.to_owned()) } else { None }
}

/// Skips stacked `#[...]` attributes, and whitespace and comments around them.
fn skip_attributes(bytes: &[u8], mut i: usize) -> usize {
    loop {
        i = skip_ws_and_comments(bytes, i);
        if i + 1 < bytes.len() && bytes[i] == b'#' && bytes[i + 1] == b'[' {
            i = skip_group(bytes, i + 1, b'[', b']');
            continue;
        }
        return i;
    }
}

/// The first word of an item after an optional `pub` / `pub(...)`, and the offset past it.
fn read_keyword_after_visibility(bytes: &[u8], start: usize) -> Option<(&str, usize)> {
    let (first, next) = read_ident(bytes, start)?;
    if first != "pub" {
        return Some((first, next));
    }
    let mut pos = skip_ws_and_comments(bytes, next);
    if pos < bytes.len() && bytes[pos] == b'(' {
        pos = skip_group(bytes, pos, b'(', b')');
    }
    read_ident(bytes, skip_ws_and_comments(bytes, pos))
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
    let end = skip_group(bytes, start + 1, b'[', b']');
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
    // Skip any stacked attributes following `#[cfg(test)]`.
    let mut i = skip_attributes(bytes, after_attr);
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
    let Some((kw, pos)) = read_keyword_after_visibility(bytes, start) else {
        return ItemKind::FieldOrExpr;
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

/// The offset past the group that starts at `start` with `open` and ends with its `close`.
fn skip_group(bytes: &[u8], start: usize, open: u8, close: u8) -> usize {
    debug_assert_eq!(bytes[start], open);
    let mut depth = 0usize;
    let mut i = start;
    while i < bytes.len() {
        if let Some(next) = skip_non_code(bytes, i) {
            i = next;
            continue;
        }
        if bytes[i] == open {
            depth += 1;
        } else if bytes[i] == close {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return i + 1;
            }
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
    if *rest.first()? == b'\\' {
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
#[path = "../../../tests/crates/dawsu-test-support/unit/rust_source.rs"]
mod tests;
