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
