//! Pure, zero-`unsafe`, cross-platform AOB wildcard matching, chunk-overlap scanning,
//! 32-bit `.NET String` decoding, and `osu!stable` `Songs/` folder resolution.

use std::path::{Path, PathBuf};

/// Maximum UTF-16 code units accepted when decoding a `.NET` string from remote process memory.
pub const MAX_CSHARP_STRING_CHARS: usize = 1024;

/// Compiled array-of-bytes pattern with optional `??` wildcards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AobPattern {
    bytes: Vec<Option<u8>>,
}

impl AobPattern {
    /// Parses a whitespace-separated hex signature such as `"5E 5F ?? A1"`.
    pub fn parse(spec: &str) -> Option<Self> {
        let mut bytes = Vec::new();
        for tok in spec.split_whitespace() {
            if tok == "?" || tok == "??" {
                bytes.push(None);
            } else if tok.len() == 2 {
                bytes.push(Some(u8::from_str_radix(tok, 16).ok()?));
            } else {
                return None;
            }
        }
        (!bytes.is_empty()).then_some(Self { bytes })
    }

    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Invokes `on_match` for every starting offset of this pattern inside `haystack`;
    /// stops early when `on_match` returns `true`.
    pub fn find_all<F>(&self, haystack: &[u8], mut on_match: F)
    where
        F: FnMut(usize) -> bool,
    {
        let n = self.bytes.len();
        if n == 0 || haystack.len() < n {
            return;
        }
        let first_fixed = self.bytes.iter().enumerate().find_map(|(i, b)| b.map(|v| (i, v)));
        let limit = haystack.len() - n;
        let mut i = 0usize;
        while i <= limit {
            if let Some((anchor_idx, anchor_byte)) = first_fixed
                && haystack[i + anchor_idx] != anchor_byte
            {
                i += 1;
                continue;
            }
            let matched = self.bytes.iter().enumerate().all(|(j, pat)| pat.is_none_or(|b| haystack[i + j] == b));
            if matched && on_match(i) {
                return;
            }
            i += 1;
        }
    }
}

/// Scans a logical contiguous memory region `[base_addr, base_addr + region_len)` in chunks of at
/// most `chunk_size` bytes while overlapping `overlap` bytes between consecutive chunks so no AOB
/// pattern straddling a chunk boundary is ever missed.
pub fn scan_chunked_region<R, M>(base_addr: usize, region_len: usize, chunk_size: usize, overlap: usize, buf: &mut Vec<u8>, mut read_chunk: R, mut on_chunk: M)
where
    R: FnMut(usize, &mut [u8]) -> usize,
    M: FnMut(usize, &[u8]) -> bool,
{
    if region_len == 0 || chunk_size == 0 {
        return;
    }
    let step_back = overlap.min(chunk_size.saturating_sub(1));
    let mut offset = 0usize;
    while offset < region_len {
        let to_read = (region_len - offset).min(chunk_size);
        if buf.len() < to_read {
            buf.resize(to_read, 0);
        }
        let Some(addr) = base_addr.checked_add(offset) else {
            break;
        };
        let got = read_chunk(addr, &mut buf[..to_read]);
        if got == 0 {
            break;
        }
        if on_chunk(addr, &buf[..got]) {
            return;
        }
        if offset + got >= region_len {
            break;
        }
        let advance = got.saturating_sub(step_back).max(1);
        offset = offset.saturating_add(advance);
    }
}

/// Decodes a 32-bit `.NET` `System.String` memory layout starting at the object base:
/// - `+0x00`: method table pointer (`u32`)
/// - `+0x04`: `m_stringLength` (`i32` UTF-16 code-unit count, `0..=MAX_CSHARP_STRING_CHARS`)
/// - `+0x08`: inline UTF-16 LE characters (`[u16; len]`)
pub fn decode_csharp_string(raw: &[u8]) -> Option<String> {
    if raw.len() < 8 {
        return None;
    }
    let char_len = i32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]);
    if char_len < 0 || (char_len as usize) > MAX_CSHARP_STRING_CHARS {
        return None;
    }
    let char_len = char_len as usize;
    let byte_end = 8usize.checked_add(char_len.checked_mul(2)?)?;
    if raw.len() < byte_end {
        return None;
    }
    let mut units = Vec::with_capacity(char_len);
    for pair in raw[8..byte_end].as_chunks::<2>().0 {
        units.push(u16::from_le_bytes(*pair));
    }
    String::from_utf16(&units).ok()
}

/// Resolves an `osu!stable` `Songs` folder from an optional in-memory `BeatmapDirectory` string
/// (which is often relative like `"Songs"`), falling back to `osu!.<user>.cfg` and `<game>/Songs`.
pub fn resolve_songs_folder(game_dir: &Path, memory_songs_folder: Option<&str>) -> Option<PathBuf> {
    if let Some(raw) = memory_songs_folder.map(str::trim).filter(|s| !s.is_empty()) {
        let p = Path::new(raw);
        let candidate = if p.is_absolute() { p.to_path_buf() } else { game_dir.join(p) };
        if std::fs::metadata(&candidate).ok().is_some_and(|m| m.is_dir()) {
            return Some(candidate);
        }
    }
    if let Ok(entries) = std::fs::read_dir(game_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else { continue };
            if name_str.starts_with("osu!.")
                && name_str.ends_with(".cfg")
                && entry.file_type().is_ok_and(|ft| ft.is_file())
                && let Ok(text) = std::fs::read_to_string(entry.path())
            {
                for line in text.lines() {
                    if let Some((k, v)) = line.split_once('=')
                        && k.trim().eq_ignore_ascii_case("BeatmapDirectory")
                    {
                        let val = v.trim();
                        if !val.is_empty() {
                            let p = Path::new(val);
                            let cand = if p.is_absolute() { p.to_path_buf() } else { game_dir.join(p) };
                            if std::fs::metadata(&cand).ok().is_some_and(|m| m.is_dir()) {
                                return Some(cand);
                            }
                        }
                    }
                }
            }
        }
    }
    let default_songs = game_dir.join("Songs");
    std::fs::metadata(&default_songs).ok().is_some_and(|m| m.is_dir()).then_some(default_songs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aob_pattern_matches_exact_and_wildcards() {
        let pat = AobPattern::parse("5E 5F ?? ?? A1 ?? 04").unwrap();
        let data = [0x00, 0x5E, 0x5F, 0xAA, 0xBB, 0xA1, 0x12, 0x04, 0x5E, 0x5F, 0x11, 0x22, 0xA1, 0xFF, 0x04];
        let mut hits = Vec::new();
        pat.find_all(&data, |off| {
            hits.push(off);
            false
        });
        assert_eq!(hits, vec![1, 8]);
        assert!(AobPattern::parse("").is_none());
        assert!(AobPattern::parse("ZZ").is_none());
    }

    #[test]
    fn chunk_overlap_scanner_finds_pattern_straddling_boundary() {
        let pat = AobPattern::parse("F8 01 74 04 83 65").unwrap();
        let mut region = [0x90u8; 64];
        // Place signature right across a 32-byte chunk boundary (bytes 29..35).
        region[29..35].copy_from_slice(&[0xF8, 0x01, 0x74, 0x04, 0x83, 0x65]);
        let mut scratch = Vec::new();
        let mut found = None;
        scan_chunked_region(
            0x1000,
            region.len(),
            32,
            pat.len() - 1,
            &mut scratch,
            |addr, dst| {
                let off = addr - 0x1000;
                let n = dst.len().min(region.len().saturating_sub(off));
                dst[..n].copy_from_slice(&region[off..off + n]);
                n
            },
            |addr, chunk| {
                pat.find_all(chunk, |rel| {
                    found = Some(addr + rel);
                    true
                });
                found.is_some()
            },
        );
        assert_eq!(found, Some(0x1000 + 29));
    }

    #[test]
    fn decode_csharp_string_handles_unicode_and_rejects_oversize() {
        let text = "Sennzai - 音 [Hard].osu";
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut raw = Vec::new();
        raw.extend_from_slice(&0x1234_5678u32.to_le_bytes());
        raw.extend_from_slice(&(units.len() as i32).to_le_bytes());
        for u in units {
            raw.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode_csharp_string(&raw).as_deref(), Some(text));

        // Reject negative and huge lengths safely.
        let bad_neg = [0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF];
        assert!(decode_csharp_string(&bad_neg).is_none());
        let bad_huge = [0, 0, 0, 0, 0x00, 0x10, 0x00, 0x00];
        assert!(decode_csharp_string(&bad_huge).is_none());
    }
}
