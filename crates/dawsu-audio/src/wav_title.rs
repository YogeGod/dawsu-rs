//! The name of the instrument inside a WAV that dawsu! made, as standard RIFF `LIST/INFO` text.
//! The file keeps its osu! name (`drum-hitnormal.wav`) and still says it is the kick. It goes
//! after the audio, where players that do not know it skip it.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// `ISFT` text that marks a title as ours: other programs put track titles in theirs.
const SOFTWARE: &[u8] = b"dawsu!";
const MAX_TITLE_BYTES: usize = 200;
const MAX_LIST_BYTES: u32 = 4096;
const MAX_CHUNKS: usize = 64;

fn push_text(out: &mut Vec<u8>, id: &[u8; 4], text: &[u8]) {
    out.extend_from_slice(id);
    out.extend_from_slice(&(text.len() as u32 + 1).to_le_bytes());
    out.extend_from_slice(text);
    // Zero-terminated, and padded to an even size.
    out.resize(out.len() + 1 + usize::from(text.len().is_multiple_of(2)), 0);
}

/// Adds `title` to a complete WAV file. An empty title or a file that is not a WAV stays as it is.
pub fn add_wav_title(wav: &mut Vec<u8>, title: &str) {
    let title: String = title.chars().filter(|c| !c.is_control()).collect();
    let mut end = title.trim().len().min(MAX_TITLE_BYTES);
    let title = title.trim();
    while !title.is_char_boundary(end) {
        end -= 1;
    }
    if end == 0 || wav.len() < 12 || &wav[..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return;
    }
    let mut list = b"INFO".to_vec();
    push_text(&mut list, b"ISFT", SOFTWARE);
    push_text(&mut list, b"INAM", &title.as_bytes()[..end]);
    // A RIFF size is 32 bits.
    if u32::try_from(wav.len() + 1 + 8 + list.len()).is_err() {
        return;
    }
    if wav.len() % 2 == 1 {
        wav.push(0);
    }
    wav.extend_from_slice(b"LIST");
    wav.extend_from_slice(&(list.len() as u32).to_le_bytes());
    wav.extend_from_slice(&list);
    let riff = (wav.len() - 8) as u32;
    wav[4..8].copy_from_slice(&riff.to_le_bytes());
}

/// The title [`add_wav_title`] gave the WAV at `path`. Reads the chunk headers, not the audio.
pub fn read_wav_title(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut head = [0; 12];
    file.read_exact(&mut head).ok()?;
    if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
        return None;
    }
    for _ in 0..MAX_CHUNKS {
        let mut chunk = [0; 8];
        file.read_exact(&mut chunk).ok()?;
        let size = u32::from_le_bytes(chunk[4..].try_into().ok()?);
        if &chunk[..4] == b"LIST" && size <= MAX_LIST_BYTES {
            let mut list = vec![0; size as usize];
            file.read_exact(&mut list).ok()?;
            if let Some(title) = own_title(&list) {
                return Some(title);
            }
            file.seek(SeekFrom::Current(i64::from(size % 2))).ok()?;
        } else {
            file.seek(SeekFrom::Current(i64::from(size) + i64::from(size % 2))).ok()?;
        }
    }
    None
}

fn own_title(list: &[u8]) -> Option<String> {
    let mut rest = list.strip_prefix(b"INFO")?;
    let (mut ours, mut title) = (false, None);
    while rest.len() >= 8 {
        let size = u32::from_le_bytes(rest[4..8].try_into().ok()?) as usize;
        let text = rest.get(8..8usize.checked_add(size)?)?;
        let text = &text[..text.iter().position(|&b| b == 0).unwrap_or(text.len())];
        match &rest[..4] {
            b"ISFT" => ours = text == SOFTWARE,
            b"INAM" if text.len() <= MAX_TITLE_BYTES => {
                let text = std::str::from_utf8(text).ok()?;
                title = Some(text.trim().to_owned()).filter(|t| !t.is_empty() && !t.contains(char::is_control));
            }
            _ => {}
        }
        rest = rest.get(8 + size + size % 2..).unwrap_or(&[]);
    }
    title.filter(|_| ours)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    fn wav(samples: usize) -> Vec<u8> {
        let data = (samples * 2) as u32;
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&(36 + data).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        for v in [1u16, 1] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        wav.extend_from_slice(&44_100u32.to_le_bytes());
        wav.extend_from_slice(&88_200u32.to_le_bytes());
        for v in [2u16, 16] {
            wav.extend_from_slice(&v.to_le_bytes());
        }
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data.to_le_bytes());
        wav.extend((0..samples).flat_map(|i| ((i % 50) as i16 * 200).to_le_bytes()));
        wav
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
}
