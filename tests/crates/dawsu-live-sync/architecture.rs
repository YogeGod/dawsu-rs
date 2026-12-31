use std::fs;
use std::path::{Path, PathBuf};

fn parse_dotted_crate(header: &str, prefix: &str) -> Option<String> {
    let rest = header.strip_prefix(prefix)?;
    let crate_name = rest.split('.').next()?.trim().trim_matches('"');
    (!crate_name.is_empty()).then(|| crate_name.to_owned())
}

fn production_dependencies(manifest: &str) -> Vec<String> {
    let mut deps = Vec::new();
    let mut in_prod_deps = false;
    for raw in manifest.lines() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let section = line[1..line.len() - 1].trim();
            in_prod_deps = false;
            if section == "dependencies" {
                in_prod_deps = true;
            } else if let Some(crate_name) = parse_dotted_crate(section, "dependencies.") {
                deps.push(crate_name);
            } else if section.starts_with("target.") {
                if section.ends_with(".dependencies") {
                    in_prod_deps = true;
                } else if let Some(idx) = section.find(".dependencies.")
                    && let Some(crate_name) = parse_dotted_crate(&section[idx..], ".dependencies.")
                {
                    deps.push(crate_name);
                }
            }
            continue;
        }
        if in_prod_deps && let Some((name, _)) = line.split_once('=') {
            let key = name.split('.').next().unwrap_or("").trim().trim_matches('"');
            if !key.is_empty() {
                deps.push(key.to_owned());
            }
        }
    }
    deps
}

#[test]
fn live_sync_uses_only_allowed_production_dependencies() {
    for dependency in production_dependencies(include_str!("../../../crates/dawsu-live-sync/Cargo.toml")) {
        assert!(
            matches!(dependency.as_str(), "dawsu-foundation" | "dawsu-osu-format" | "dawsu-hitsounding" | "serde" | "serde_json"),
            "unexpected dawsu-live-sync dependency: {dependency}",
        );
    }
}

#[test]
fn production_dependencies_parses_inline_and_dotted_tables() {
    let manifest = r#"
[package]
name = "example"

[dependencies]
serde = "1"
foo.workspace = true

[dependencies.tokio]
version = "1"

[dependencies.tokio.features]
sync = true

[target.'cfg(windows)'.dependencies]
windows-sys = "0.59"

[target.'cfg(windows)'.dependencies.winapi]
version = "0.3"

[dev-dependencies]
tempfile = "3"

[dev-dependencies.insta]
version = "1"

[target.'cfg(unix)'.dev-dependencies.libc]
version = "0.2"
"#;
    assert_eq!(production_dependencies(manifest), vec!["serde", "foo", "tokio", "tokio", "windows-sys", "winapi"]);
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

fn strip_comments_and_literals(source: &str) -> String {
    let bytes = source.as_bytes();
    let mut out = String::with_capacity(source.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i..].starts_with(b"//") {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i..].starts_with(b"/*") {
            i += 2;
            let mut depth = 1usize;
            while i < bytes.len() && depth > 0 {
                if bytes[i..].starts_with(b"/*") {
                    depth += 1;
                    i += 2;
                } else if bytes[i..].starts_with(b"*/") {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            out.push(' ');
            continue;
        }
        let ident_prev = i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
        if !ident_prev && let Some(after_raw) = raw_string_prefix(&bytes[i..]) {
            let hashes = after_raw.0;
            i += after_raw.1;
            while i < bytes.len() {
                if bytes[i] == b'"' && bytes[i + 1..].iter().take(hashes).all(|&b| b == b'#') && bytes[i + 1..].len() >= hashes {
                    i += 1 + hashes;
                    break;
                }
                i += 1;
            }
            out.push(' ');
            continue;
        }
        if bytes[i] == b'"' || (!ident_prev && (bytes[i..].starts_with(b"b\"") || bytes[i..].starts_with(b"c\""))) {
            i += if bytes[i] == b'"' { 1 } else { 2 };
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(bytes.len());
                } else if bytes[i] == b'"' {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            out.push(' ');
            continue;
        }
        if bytes[i] == b'\'' || (!ident_prev && bytes[i..].starts_with(b"b'")) {
            let start = if bytes[i] == b'\'' { i } else { i + 1 };
            if bytes.get(start + 1) == Some(&b'\\') {
                i = (start + 3).min(bytes.len());
                while i < bytes.len() && bytes[i] != b'\'' {
                    i += 1;
                }
                i = (i + 1).min(bytes.len());
                out.push(' ');
                continue;
            }
            if let Some(ch) = source[start + 1..].chars().next()
                && !matches!(ch, '\r' | '\n')
                && source[start + 1 + ch.len_utf8()..].starts_with('\'')
            {
                i = start + 1 + ch.len_utf8() + 1;
                out.push(' ');
                continue;
            }
        }
        let ch = source[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn raw_string_prefix(slice: &[u8]) -> Option<(usize, usize)> {
    let prefix_len = if slice.starts_with(b"br") || slice.starts_with(b"cr") {
        2
    } else if slice.starts_with(b"r") {
        1
    } else {
        return None;
    };
    let hashes = slice[prefix_len..].iter().take_while(|&&b| b == b'#').count();
    (slice.get(prefix_len + hashes) == Some(&b'"')).then_some((hashes, prefix_len + hashes + 1))
}

#[test]
fn unsafe_is_confined_to_stable_reader() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src_dir = root.join("src");
    let stable_reader = src_dir.join("stable_reader.rs");
    let mut files = Vec::new();
    collect_rs_files(&src_dir, &mut files);
    collect_rs_files(&root.join("../../tests/crates/dawsu-live-sync/unit"), &mut files);
    assert!(files.contains(&stable_reader));
    for path in files {
        if path == stable_reader {
            continue;
        }
        let stripped = strip_comments_and_literals(&fs::read_to_string(&path).unwrap());
        let has_unsafe = stripped.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').any(|tok| tok == "unsafe");
        assert!(!has_unsafe, "unsafe token found outside stable_reader.rs: {}", path.display());
    }
}
