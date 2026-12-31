//! Audio decoding parity tests against osu!'s BASS decoder (`tools/lazer-oracle -- --audio`).
//!
//! Synthetic 44.1 kHz stereo 1-second fixtures (`click_lame.mp3`, `click_nolame.mp3`,
//! `click_vorbis.ogg`) contain a 1 kHz sine click starting at frame 4410 (100.0 ms).
//! BASS 2.4.17.48 (`BASS_CONFIG_MP3_OLDGAPS=1`, `Decode | Prescan | Float`) reports:
//! - `click_lame.mp3`:   `decoded_frames = 44100`, `first_frame_above(0.01) = 4411`
//! - `click_nolame.mp3`: `decoded_frames = 46080`, `first_frame_above(0.01) = 5516` (`4411 + 1105`)
//! - `click_vorbis.ogg`: `decoded_frames = 44100`, `first_frame_above(0.01) = 4411`

use dawsu_audio::{AudioClip, decode, decode_bytes};
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/crates/dawsu-audio/fixtures").join(name)
}

fn first_frame_above(clip: &AudioClip, threshold: f32) -> usize {
    clip.samples.chunks_exact(clip.channels).position(|frame| frame.iter().any(|s| s.abs() > threshold)).expect("expected an audible click frame")
}

/// Computes the standard Ogg page CRC-32 (polynomial `0x04C11DB7`, MSB-first, no reflection/xor).
fn ogg_crc32(page: &[u8]) -> u32 {
    let mut crc = 0u32;
    for &byte in page {
        crc ^= u32::from(byte) << 24;
        for _ in 0..8 {
            if (crc & 0x8000_0000) != 0 {
                crc = (crc << 1) ^ 0x04C1_1DB7;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

#[test]
fn mp3_and_ogg_first_audible_frame_matches_bass_oracle() {
    // 1. LAME-tagged MP3: trims 1105 leading encoder/decoder delay frames, matching BASS.
    let lame = decode(&fixture("click_lame.mp3")).unwrap();
    let lame_frames = lame.samples.len() / lame.channels;
    let lame_click = first_frame_above(&lame, 0.01);
    assert_eq!((lame.sample_rate, lame.channels), (44_100, 2));
    assert!((lame_frames as isize - 44_100).abs() <= 2, "lame decoded frames: {lame_frames}");
    assert!((lame_click as isize - 4_411).abs() <= 2, "lame click frame {lame_click} vs BASS oracle 4411");

    // 2. Non-LAME MP3 (no Xing/LAME header): keeps leading 1105 frames, matching BASS.
    let nolame = decode(&fixture("click_nolame.mp3")).unwrap();
    let nolame_click = first_frame_above(&nolame, 0.01);
    assert_eq!((nolame.sample_rate, nolame.channels), (44_100, 2));
    assert!((nolame_click as isize - 5_516).abs() <= 2, "nolame click frame {nolame_click} vs BASS oracle 5516");

    // 3. Ogg Vorbis: trims start/end cleanly with exact frame alignment, matching BASS.
    let vorbis = decode(&fixture("click_vorbis.ogg")).unwrap();
    let vorbis_frames = vorbis.samples.len() / vorbis.channels;
    let vorbis_click = first_frame_above(&vorbis, 0.01);
    assert_eq!((vorbis.sample_rate, vorbis.channels), (44_100, 2));
    assert_eq!(vorbis_frames, 44_100, "vorbis decoded frames: {vorbis_frames}");
    assert!((vorbis_click as isize - 4_411).abs() <= 2, "vorbis click frame {vorbis_click} vs BASS oracle 4411");
}

#[test]
fn ogg_vorbis_ignores_midstream_page_trim_drift() {
    let original = std::fs::read(fixture("click_vorbis.ogg")).unwrap();
    let baseline = decode_bytes(original.clone(), Some("ogg")).unwrap();
    let baseline_frames = baseline.samples.len() / baseline.channels;
    let baseline_click = first_frame_above(&baseline, 0.01);

    // Locate an intermediate audio OggS page (non-BOS, non-EOS, granule_position > 1000) and
    // reduce its granule position by 200 samples so Symphonia's Ogg demuxer sets `trim_end > 0`
    // on a mid-stream packet. BASS ignores mid-stream trims; our decoder must do the same.
    let mut mutated = original.clone();
    let mut pos = 0usize;
    let mut patched_page = false;
    while pos + 27 <= mutated.len() && &mutated[pos..pos + 4] == b"OggS" {
        let header_type = mutated[pos + 5];
        let granule = i64::from_le_bytes(mutated[pos + 6..pos + 14].try_into().unwrap());
        let segments = usize::from(mutated[pos + 26]);
        let body_len: usize = mutated[pos + 27..pos + 27 + segments].iter().map(|&b| usize::from(b)).sum();
        let page_len = 27 + segments + body_len;
        let is_bos = (header_type & 0x02) != 0;
        let is_eos = (header_type & 0x04) != 0;
        if !is_bos && !is_eos && granule > 1_000 && !patched_page {
            let drifted = granule - 200;
            mutated[pos + 6..pos + 14].copy_from_slice(&drifted.to_le_bytes());
            mutated[pos + 22..pos + 26].copy_from_slice(&[0, 0, 0, 0]);
            let crc = ogg_crc32(&mutated[pos..pos + page_len]);
            mutated[pos + 22..pos + 26].copy_from_slice(&crc.to_le_bytes());
            patched_page = true;
            break;
        }
        pos += page_len;
    }
    assert!(patched_page, "expected at least one intermediate audio page in click_vorbis.ogg");

    let decoded = decode_bytes(mutated, Some("ogg")).unwrap();
    let decoded_frames = decoded.samples.len() / decoded.channels;
    let decoded_click = first_frame_above(&decoded, 0.01);
    assert_eq!(decoded_frames, baseline_frames, "mid-stream Ogg granule drift must not drop audio frames");
    assert_eq!(decoded_click, baseline_click, "mid-stream Ogg granule drift must not shift audio timing");
}
