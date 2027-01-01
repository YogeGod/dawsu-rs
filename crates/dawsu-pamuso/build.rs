//! Compiles pamuso and dawsu!'s own C file with Clang. pamuso is C23, which Microsoft's compiler cannot build.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    for path in ["build.rs", "pamuso", "csrc"] {
        println!("cargo::rerun-if-changed={path}");
    }
    for name in ["DAWSU_PAMUSO_CC", "LIBCLANG_PATH"] {
        println!("cargo::rerun-if-env-changed={name}");
    }
    let msvc = env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|v| v == "msvc");
    let clang = clang();
    if !Command::new(&clang).arg("--version").output().is_ok_and(|o| o.status.success()) {
        println!(
            "cargo::error=dawsu! needs Clang to build pamuso, and `{}` does not run: install LLVM (https://releases.llvm.org) and set LIBCLANG_PATH to its `bin` folder, or DAWSU_PAMUSO_CC to the compiler itself.",
            clang.display()
        );
        return;
    }

    // The second flag: a curve point too big for an `int` gives some number instead of undefined behaviour.
    let mut flags = vec!["-std=gnu2x", "-fno-strict-float-cast-overflow"];
    if msvc {
        // The same C library as Rust's own code.
        let fixed = env::var("CARGO_CFG_TARGET_FEATURE").is_ok_and(|v| v.split(',').any(|feature| feature == "crt-static"));
        flags.push(if fixed { "-fms-runtime-lib=static" } else { "-fms-runtime-lib=dll" });
    }
    let mut own = cc::Build::new();
    own.compiler(clang).include("pamuso/include").flags(flags).warnings(false);
    let mut pamuso = own.clone();
    let header = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("csrc/files.h");
    pamuso.flag("-include").flag(&header);
    for name in ["file_handler", "hitobject", "hitsample", "hitsound", "reader", "timingpoint", "writer"] {
        pamuso.file(format!("pamuso/src/{name}.c"));
    }
    // One library for both, because each calls the other.
    let objects = pamuso.flag("-w").compile_intermediates();
    own.file("csrc/reading.c").objects(objects).compile("dawsu_pamuso");
}

/// The compiler `DAWSU_PAMUSO_CC` names, else the one in the folder `LIBCLANG_PATH`, else the one on the PATH.
fn clang() -> PathBuf {
    if let Some(compiler) = env::var_os("DAWSU_PAMUSO_CC") {
        let compiler = PathBuf::from(compiler);
        // dawsu! asked for `clang-cl` here until pamuso 1.0.1. Clang is in the same folder.
        let old = compiler.file_stem().is_some_and(|name| name == "clang-cl");
        return if old { compiler.with_file_name(format!("clang{}", env::consts::EXE_SUFFIX)) } else { compiler };
    }
    env::var_os("LIBCLANG_PATH")
        .map(|folder| Path::new(&folder).join(format!("clang{}", env::consts::EXE_SUFFIX)))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| "clang".into())
}
