use super::*;
use std::io::Cursor;

fn header(tag: &[u8; 4], count: u32) -> Vec<u8> {
    let mut b = vec![0; 417 * 4];
    for frame in b.as_chunks_mut::<417>().0 {
        frame[..4].copy_from_slice(&[255, 251, 144, 0]);
    }
    b[36..40].copy_from_slice(tag);
    b[43] = 15;
    b[44..48].copy_from_slice(&count.to_be_bytes());
    b[48..52].copy_from_slice(&1668_u32.to_be_bytes());
    b
}

fn detect(b: &[u8], frames: usize) -> i32 {
    lead(&mut Cursor::new(b), 44100, 2, frames).unwrap_or_default()
}

#[test]
fn observed_packet_and_trim_conventions() {
    let mut b = header(b"Info", 3);
    b[156..160].copy_from_slice(b"LAME");
    assert_eq!(detect(&b, 3456 - 529), -529);
    b[177] = 36;
    assert_eq!(detect(&b, 3456 - 529), 0);
    b[156..165].copy_from_slice(b"SIT4.50.0");
    b[47] = 4;
    b[178] = 6;
    b[179] = 147;
    assert_eq!(detect(&b, 3456), 1105);
    let mut x = header(b"Xing", 3);
    x[43] = 7;
    assert_eq!(detect(&x, 4608), 0);
    x[5] = 1;
    assert_eq!(detect(&x, 4608), 1152);
    assert_eq!(detect(&x, 3456), 0);
    let mut v = header(b"VBRI", 0);
    v[418] = 250; // VBRI may be followed by a CRC-protected audio packet.
    v[40..54].copy_from_slice(&[0, 1, 13, 177, 0, 100, 0, 0, 6, 132, 0, 0, 0, 4]);
    assert_eq!(detect(&v, 3456), 2353);
    v[42..44].fill(255);
    assert_eq!(detect(&v, 3456), 0);
}

#[test]
fn malformed_or_unsupported_is_unchanged() {
    let mut b = header(b"Info", 3);
    b[156..160].copy_from_slice(b"Lavc");
    for n in 0..421 {
        assert_eq!(detect(&b[..n], 2927), 0);
    }
    assert_eq!(lead(&mut Cursor::new(&b), 44100, 1, 2927), None);
    assert_eq!(detect(&b, usize::MAX), 0);
    b[44..48].fill(255);
    assert_eq!(detect(&b, 2927), 0);
    assert_eq!(detect(b"ID3\x04\0\0\xff\xff\xff\xff", 2927), 0);
}

#[test]
fn moves_whole_frames_and_respects_limits() {
    let mut v = vec![1., 2., 3., 4., 5., 6.];
    shift(&mut v, 2, 1, 4, &|| false).unwrap();
    assert_eq!(v, [3., 4., 5., 6.]);
    shift(&mut v, 2, -1, 4, &|| false).unwrap();
    assert_eq!(v, [0., 0., 3., 4., 5., 6.]);
    assert!(shift(&mut v, 2, -1, 4, &|| false).is_err());
    assert!(shift(&mut v, 2, 3, 4, &|| false).is_err());
    assert!(shift(&mut v, 1, 1, 8, &|| true).is_err());
    shift(&mut v, 1, 1, 8, &|| false).unwrap();
    assert_eq!(v, [0., 3., 4., 5., 6.]);
}

#[test]
fn id3_size_is_synchsafe_and_only_the_first_packet_counts() {
    let mut tag = b"ID3\x04\0\0\0\0\x01\x01".to_vec();
    tag.resize(139, 0);
    let mut b = header(b"Info", 3);
    b[156..160].copy_from_slice(b"Lavf");
    tag.extend_from_slice(&b);
    assert_eq!(detect(&tag, 2927), -529);
    tag[9] = 0;
    assert_eq!(detect(&tag, 2927), 0);
    assert_eq!(lead(&mut Cursor::new(&b), 48000, 2, 2927), None);
    b[417] = 0;
    assert_eq!(detect(&b, 2927), 0);
}

#[test]
fn chunk_boundaries_cancel_and_arithmetic_bounds() {
    let original: Vec<_> = (0..150000).map(|i| i as f32).collect();
    let mut v = original.clone();
    shift(&mut v, 2, -529, 76000, &|| false).unwrap();
    assert_eq!(&v[1058..], &original);
    shift(&mut v, 2, 529, 76000, &|| false).unwrap();
    assert_eq!(v, original);
    assert!(shift(&mut v, usize::MAX, 2, usize::MAX, &|| false).is_err());
    assert!(shift(&mut v, 2, i32::MIN, usize::MAX, &|| false).is_err());
    for n in [-529, 1105] {
        let calls = std::cell::Cell::new(0);
        let mut v = original.clone();
        assert!(
            shift(&mut v, 2, n, 76000, &|| {
                calls.set(calls.get() + 1);
                calls.get() == 3
            })
            .is_err()
        );
        assert_eq!(calls.get(), 3);
    }
}
