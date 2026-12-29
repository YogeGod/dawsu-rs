//! Match the measured BASS oldgaps=1 time origin in the timing session only.
//! Positive lead is extra PCM before the signal. Padding restores time, not lost audio.
use super::{BROKEN, check};
use std::io::{Read, Seek, SeekFrom};

#[cfg(test)]
mod tests;

pub(super) fn adjust(path: &std::path::Path, clip: &mut dawsu_audio::AudioClip, limit: usize, cancel: &dyn Fn() -> bool) -> Result<(), String> {
    check(cancel)?;
    let mut file = std::fs::File::open(path).map_err(|_| BROKEN)?;
    if let Some(n) = lead(&mut file, clip.sample_rate, clip.channels, clip.samples.len() / clip.channels) {
        shift(&mut clip.samples, clip.channels, n, limit, cancel)?;
    }
    Ok(())
}

// MPEG-1 Layer III stereo. Only the tag packet must be unprotected.
fn packet(h: &[u8], rate: u32) -> Option<usize> {
    let kbps = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0][usize::from(h[2] >> 4)];
    if h[0] != 255 || h[1] & 0xfe != 250 || h[3] >> 6 == 3 || kbps == 0 || [44100, 48000, 32000, 0][usize::from((h[2] >> 2) & 3)] != rate || rate == 0 {
        return None;
    }
    Some(144000 * kbps / rate as usize + usize::from((h[2] >> 1) & 1))
}

fn lead(input: &mut (impl Read + Seek), rate: u32, channels: usize, frames: usize) -> Option<i32> {
    if channels != 2 {
        return None;
    }
    let mut id = [0; 10];
    input.read_exact(&mut id).ok()?;
    let start = if &id[..3] == b"ID3" {
        if !matches!(id[3], 3 | 4) || id[5] & 0x1f != 0 || id[6..].iter().any(|&v| v >= 128) {
            return None;
        }
        10 + id[6..].iter().fold(0u64, |n, &v| (n << 7) + u64::from(v))
    } else {
        0
    };
    input.seek(SeekFrom::Start(start)).ok()?;
    let mut b = [0; 192];
    input.read_exact(&mut b).ok()?;
    let size = packet(&b, rate)?;
    if b[1] != 251 || size < b.len() {
        return None;
    }
    input.seek(SeekFrom::Start(start + size as u64)).ok()?;
    let mut next = [0; 4];
    input.read_exact(&mut next).ok()?;
    packet(&next, rate)?;
    let word = |i: usize| u32::from_be_bytes(b[i..i + 4].try_into().unwrap()) as usize;
    let empty = b[4..36].iter().all(|&x| x == 0);
    let count = word(if &b[36..40] == b"VBRI" { 50 } else { 44 }).checked_mul(1152)?;
    match &b[36..40] {
        // Symphonia treats nonempty side information as audio, including the Xing packet.
        b"Xing" if !empty && word(40) == 7 && frames == count.checked_add(1152)? => Some(1152),
        // Only this observed VBRI v1 delay. Its count and delay include the tag packet.
        b"VBRI" if empty && word(40) == (1 << 16 | 3505) && count == frames.checked_add(1152)? => Some(3505 - 1152),
        b"Info" if empty && word(40) == 15 => {
            // All four optional fields precede the encoder and packed 12-bit delay/padding.
            let trim = word(176) & 0xffffff;
            if matches!(&b[156..160], b"LAME" | b"Lavc" | b"Lavf") && trim == 0 && frames.checked_add(529)? == count {
                Some(-529)
            } else if &b[156..165] == b"SIT4.50.0" && trim >> 12 == 576 && trim & 4095 >= 529 && frames.checked_add(1152)? == count {
                Some(576 + 529)
            } else {
                None
            }
        }
        _ => None,
    }
}

// Move in bounded chunks so a cancelled load can discard even a long clip promptly.
fn shift(v: &mut Vec<f32>, channels: usize, lead: i32, limit: usize, cancel: &dyn Fn() -> bool) -> Result<(), String> {
    check(cancel)?;
    let amount = (lead.unsigned_abs() as usize).checked_mul(channels).ok_or(BROKEN)?;
    let old = v.len();
    if !(1..=2).contains(&channels) || !old.is_multiple_of(channels) || amount >= old {
        return Err(BROKEN.into());
    }
    if lead < 0 {
        let new = old.checked_add(amount).ok_or(BROKEN)?;
        if new / channels >= limit {
            return Err(BROKEN.into());
        }
        v.try_reserve_exact(amount).map_err(|_| BROKEN)?;
        v.resize(new, 0.);
        let mut end = old;
        while end > 0 {
            check(cancel)?;
            let start = end.saturating_sub(65536);
            v.copy_within(start..end, start + amount);
            end = start;
        }
        v[..amount].fill(0.);
    } else {
        for start in (amount..old).step_by(65536) {
            check(cancel)?;
            v.copy_within(start..(start + 65536).min(old), start - amount);
        }
        v.truncate(old - amount);
    }
    Ok(())
}
