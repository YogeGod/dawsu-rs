//! Compile with rustc --edition 2024 and run from the workspace root.

#[allow(dead_code)]
#[path = "../crates/dawsu-test-support/src/rust_source.rs"]
mod rust_source;

use std::{fs, io, path::Path};

const BASELINE: usize = 78_924; // 26 December 2026

fn main() -> io::Result<()> {
    let source = Path::new("crates/dawsu-application/src");
    let mut total = 0;
    for file in rust_source::production_files(source) {
        let text = fs::read_to_string(file)?;
        total += rust_source::non_test_loc(&text);
    }

    let change = total as i64 - BASELINE as i64;
    println!("### dawsu-application source size");
    println!();
    println!("{total} production Rust lines. Baseline {BASELINE}. Change {change:+}.");
    Ok(())
}
