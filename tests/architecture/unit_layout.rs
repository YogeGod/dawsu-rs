use super::{production_files, skip_non_code, skip_ws_and_comments};
use crate::workspace_root;
use std::fs;

#[path = "workspace.rs"]
mod workspace;

fn first_test_line(source: &str) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if let Some(next) = skip_non_code(bytes, i) {
            i = next;
            continue;
        }
        if bytes[i] == b'#' {
            let open = skip_ws_and_comments(bytes, i + 1);
            if bytes.get(open) == Some(&b'[') {
                let name = skip_ws_and_comments(bytes, open + 1);
                if bytes[name..].starts_with(b"test") && bytes.get(skip_ws_and_comments(bytes, name + 4)) == Some(&b']') {
                    return Some(source[..i].matches('\n').count() + 1);
                }
            }
        }
        i += 1;
    }
    None
}

#[test]
fn unit_tests_stay_out_of_src() {
    let root = workspace_root();
    let mut violations = Vec::new();
    for (_, src) in workspace::source_roots(&root) {
        for path in production_files(&src) {
            if let Some(line) = first_test_line(&fs::read_to_string(&path).unwrap()) {
                violations.push(format!("{}:{line}", path.strip_prefix(&root).unwrap().display()));
            }
        }
    }
    assert!(violations.is_empty(), "Move #[test] functions to the package's tests/unit folder:\n{}", violations.join("\n"));
}

#[test]
fn detects_test_attributes_only_in_code() {
    let allowed = r##"// #[test]
/* nested /* #[test] */ comment */
const EXAMPLE: &str = "\"#[test]\"";
const RAW: &str = r#"a " #[test]"#;
#[cfg(test)]
#[path = "../tests/unit/lib.rs"]
mod tests;"##;
    assert_eq!(first_test_line(allowed), None);
    assert_eq!(first_test_line("#[test] fn planted() {}"), Some(1));
    assert_eq!(first_test_line("#[cfg(test)]\nmod tests {\n    # [ /* here */ test ] fn planted() {}\n}"), Some(3));
}
