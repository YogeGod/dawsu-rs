use super::*;
use dawsu_test_support::Scratch;

fn wav(samples: usize) -> Vec<u8> {
    let samples: Vec<i16> = (0..samples).map(|i| (i % 50) as i16 * 200).collect();
    dawsu_test_support::wav16(44_100, 1, &samples)
}

#[test]
fn a_title_comes_back_and_the_audio_stays_the_same() {
    let scratch = Scratch::new("wav-title");
    let path = scratch.path("drum-hitnormal.wav");
    let plain = wav(500);
    for title in ["Kick", "Snare", "Crash L + Crash R", "\u{30ad}\u{30c3}\u{30af}"] {
        let mut titled = plain.clone();
        add_wav_title(&mut titled, title);
        assert_eq!(titled.len() % 2, 0);
        assert_eq!(u32::from_le_bytes(titled[4..8].try_into().unwrap()) as usize, titled.len() - 8);
        std::fs::write(&path, &titled).unwrap();
        assert_eq!(read_wav_title(&path).as_deref(), Some(title));
        let (a, b) = (crate::decode_bytes(plain.clone(), Some("wav")).unwrap(), crate::decode_bytes(titled, Some("wav")).unwrap());
        assert_eq!(a.samples, b.samples, "{title}");
    }
}

#[test]
fn titles_from_other_programs_and_broken_files_give_none() {
    let scratch = Scratch::new("wav-title-none");
    let path = scratch.path("a.wav");
    let mut titled = wav(10);
    add_wav_title(&mut titled, "Kick");
    let mut other = titled.clone();
    let at = other.windows(6).position(|w| w == SOFTWARE).unwrap();
    other[at] = b'x';
    for bytes in [wav(10), other, titled[..titled.len() - 8].to_vec(), b"RIFF".to_vec(), Vec::new()] {
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(read_wav_title(&path), None);
    }
    let mut empty = wav(10);
    add_wav_title(&mut empty, "  ");
    assert_eq!(empty, wav(10));
    let mut long = wav(10);
    add_wav_title(&mut long, &"\u{30ad}".repeat(300));
    std::fs::write(&path, long).unwrap();
    assert_eq!(read_wav_title(&path).unwrap().chars().count(), MAX_TITLE_BYTES / 3);
}
