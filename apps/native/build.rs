//! Embeds `icons/icon.ico` into the Windows PE `.rsrc` section without external crates or `rc.exe`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const GROUP_ICON_ID: u16 = 1;
const MEMORY_FLAGS: u16 = 0x1030;
const LANG_EN_US: u16 = 0x0409;

struct IcoEntry<'a> {
    width: u8,
    height: u8,
    color_count: u8,
    planes: u16,
    bit_count: u16,
    payload: &'a [u8],
}

fn read_u16_le(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]])
}

fn parse_ico(bytes: &[u8]) -> Vec<IcoEntry<'_>> {
    assert!(bytes.len() >= 6, "icons/icon.ico header truncated");
    let reserved = read_u16_le(bytes, 0);
    let kind = read_u16_le(bytes, 2);
    let count = usize::from(read_u16_le(bytes, 4));
    assert_eq!(reserved, 0, "invalid ICO reserved header");
    assert_eq!(kind, 1, "expected ICO type 1");
    assert!(count > 0, "icons/icon.ico contains no images");

    let dir_end = 6 + count * 16;
    assert!(bytes.len() >= dir_end, "icons/icon.ico directory truncated");

    let mut entries = Vec::with_capacity(count);
    for i in 0..count {
        let off = 6 + i * 16;
        let width = bytes[off];
        let height = bytes[off + 1];
        let color_count = bytes[off + 2];
        let planes = match read_u16_le(bytes, off + 4) {
            0 => 1,
            p => p,
        };
        let bit_count = match read_u16_le(bytes, off + 6) {
            0 => 32,
            b => b,
        };
        let size = read_u32_le(bytes, off + 8) as usize;
        let img_off = read_u32_le(bytes, off + 12) as usize;
        let img_end = img_off.checked_add(size).expect("ICO entry offset overflow");
        assert!(img_end <= bytes.len(), "ICO entry {i} out of bounds");

        entries.push(IcoEntry { width, height, color_count, planes, bit_count, payload: &bytes[img_off..img_end] });
    }
    entries
}

fn push_res_entry(out: &mut Vec<u8>, res_type: u16, res_id: u16, memory_flags: u16, lang_id: u16, data: &[u8]) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&32u32.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_type.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&memory_flags.to_le_bytes());
    out.extend_from_slice(&lang_id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(data);
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

fn build_res(ico_bytes: &[u8]) -> Vec<u8> {
    let entries = parse_ico(ico_bytes);
    let mut res = Vec::with_capacity(ico_bytes.len() + 512);
    // Win32 32-bit `.res` marker header.
    push_res_entry(&mut res, 0, 0, 0, 0, &[]);

    let mut group_dir = Vec::with_capacity(6 + entries.len() * 14);
    group_dir.extend_from_slice(&0u16.to_le_bytes());
    group_dir.extend_from_slice(&1u16.to_le_bytes());
    group_dir.extend_from_slice(&(entries.len() as u16).to_le_bytes());

    for (idx, entry) in entries.iter().enumerate() {
        let icon_id = u16::try_from(idx + 1).expect("too many ICO entries");
        push_res_entry(&mut res, RT_ICON, icon_id, MEMORY_FLAGS, LANG_EN_US, entry.payload);

        group_dir.push(entry.width);
        group_dir.push(entry.height);
        group_dir.push(entry.color_count);
        group_dir.push(0);
        group_dir.extend_from_slice(&entry.planes.to_le_bytes());
        group_dir.extend_from_slice(&entry.bit_count.to_le_bytes());
        group_dir.extend_from_slice(&(entry.payload.len() as u32).to_le_bytes());
        group_dir.extend_from_slice(&icon_id.to_le_bytes());
    }

    push_res_entry(&mut res, RT_GROUP_ICON, GROUP_ICON_ID, MEMORY_FLAGS, LANG_EN_US, &group_dir);
    res
}

/// Helper builds (`--features beta-helper`, which `test-helper` turns on) only: embeds `DAWSU_BUILD_COMMIT`
/// (`<sha>` or `<sha>-dirty`, set by `tools/make-test-build.ps1`) as the build id, or `unknown`.
/// Not read from `.git/HEAD`: in a worktree `.git` is a file, and HEAD does not move on a commit.
fn embed_test_build_commit() {
    if env::var_os("CARGO_FEATURE_BETA_HELPER").is_none() {
        return;
    }
    println!("cargo:rerun-if-env-changed=DAWSU_BUILD_COMMIT");
    let commit = env::var("DAWSU_BUILD_COMMIT").unwrap_or_default();
    let commit = commit.trim();
    let valid = !commit.is_empty() && commit.len() <= 64 && commit.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    println!("cargo:rustc-env=DAWSU_BUILD_COMMIT={}", if valid { commit } else { "unknown" });
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    // Before the Windows-only return, so Linux and macOS test builds get the build id too.
    embed_test_build_commit();

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from).expect("CARGO_MANIFEST_DIR");
    let ico_path = Path::new(&manifest_dir).join("icons/icon.ico");
    let ico_bytes = fs::read(&ico_path).expect("read apps/native/icons/icon.ico");
    let res_bytes = build_res(&ico_bytes);

    let out_dir = env::var_os("OUT_DIR").map(PathBuf::from).expect("OUT_DIR");
    let res_path = out_dir.join("icon.res");
    fs::write(&res_path, res_bytes).expect("write icon.res");

    println!("cargo:rustc-link-arg-bins={}", res_path.display());
}
