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
