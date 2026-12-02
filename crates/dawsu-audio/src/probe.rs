//! Fast header-only audio metadata probing for WAV, OGG, MP3, and FLAC files.
//!
//! Reads container headers without decoding PCM samples. Standard PCM / IEEE-float WAV files
//! (including 44-byte 0-frame osu! silent WAVs) are parsed directly from RIFF chunks; FLAC, OGG,
//! MP3, and non-PCM WAV files use Symphonia's probe with bounded packet-duration fallback for
//! headerless CBR MP3s.

use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::TimeBase;

/// Maximum packets sampled when a container lacks header duration (e.g. headerless CBR MP3)
/// and the file exceeds [`EXACT_PACKET_COUNT_MAX_BYTES`].
const HEADERLESS_SAMPLE_PACKETS: usize = 64;
/// Files up to 2 MB (normal hitsounds) count exact packet durations when header duration is absent.
const EXACT_PACKET_COUNT_MAX_BYTES: u64 = 2 * 1024 * 1024;
/// Hard ceiling on packets walked for small files so malformed streams never loop indefinitely.
const MAX_SMALL_FILE_PACKETS: usize = 8_192;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioCodec {
    Wav,
    Ogg,
    Mp3,
    Flac,
}

impl AudioCodec {
    pub fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?;
        if ext.eq_ignore_ascii_case("wav") {
            Some(Self::Wav)
        } else if ext.eq_ignore_ascii_case("ogg") {
            Some(Self::Ogg)
        } else if ext.eq_ignore_ascii_case("mp3") {
            Some(Self::Mp3)
        } else if ext.eq_ignore_ascii_case("flac") {
            Some(Self::Flac)
        } else {
            None
        }
    }

    pub const fn is_lossy(self) -> bool {
        matches!(self, Self::Ogg | Self::Mp3)
    }

    pub const fn is_osu_hitsound_format(self) -> bool {
        matches!(self, Self::Wav | Self::Ogg | Self::Mp3)
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Wav => "WAV",
            Self::Ogg => "OGG",
            Self::Mp3 => "MP3",
            Self::Flac => "FLAC",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioFileMetadata {
    pub duration_ms: f64,
    pub sample_rate: u32,
    pub channels: u16,
    pub bit_depth: Option<u16>,
    pub codec: AudioCodec,
}

/// Probes audio format metadata from container headers without decoding PCM samples.
pub fn probe_metadata(path: &Path) -> Result<AudioFileMetadata, String> {
    let codec = AudioCodec::from_path(path)
        .ok_or_else(|| format!("Unsupported audio format: {}", path.display()))?;
    let file_size = std::fs::metadata(path)
        .map_err(|e| format!("Reading metadata for {}: {e}", path.display()))?
        .len();

    if codec == AudioCodec::Wav
        && let Some(meta) = probe_riff_wav_header(path)?
    {
        return Ok(meta);
    }
    if codec == AudioCodec::Flac
        && let Some(meta) = probe_flac_streaminfo_header(path)?
    {
        return Ok(meta);
    }

    probe_symphonia_header(path, codec, file_size)
}

/// Fast FLAC `STREAMINFO` header parser (4-byte `fLaC` magic + 4-byte block header + 34-byte
/// `STREAMINFO`), reading exact sample rate, channels, bit depth, and frame count in 42 bytes.
fn probe_flac_streaminfo_header(path: &Path) -> Result<Option<AudioFileMetadata>, String> {
    let mut file = File::open(path).map_err(|e| format!("Opening {}: {e}", path.display()))?;
    let mut buf = [0u8; 42];
    if file.read_exact(&mut buf).is_err() {
        return Ok(None);
    }
    if &buf[0..4] != b"fLaC" {
        return Ok(None);
    }
    let block_type = buf[4] & 0x7F;
    let block_len = u32::from_be_bytes([0, buf[5], buf[6], buf[7]]);
    if block_type != 0 || block_len < 34 {
        return Ok(None);
    }
    let packed = u64::from_be_bytes([
        buf[18], buf[19], buf[20], buf[21], buf[22], buf[23], buf[24], buf[25],
    ]);
    let sample_rate = ((packed >> 44) & 0xF_FFFF) as u32;
    let channels = (((packed >> 41) & 0x7) as u16) + 1;
    let bit_depth = (((packed >> 36) & 0x1F) as u16) + 1;
    let total_samples = packed & 0xF_FFFF_FFFF;
    // Per RFC 9639, total_samples == 0 means unknown length (streamed FLAC); fall back to Symphonia.
    if sample_rate == 0 || channels == 0 || total_samples == 0 {
        return Ok(None);
    }
    let duration_ms = sanitize_duration_ms(total_samples as f64 * 1000.0 / f64::from(sample_rate));
    Ok(Some(AudioFileMetadata {
        duration_ms,
        sample_rate,
        channels,
        bit_depth: Some(bit_depth),
        codec: AudioCodec::Flac,
    }))
}

/// Fast RIFF header parser for standard PCM (1), IEEE-float (3), and WAVE_FORMAT_EXTENSIBLE WAVs.
/// Handles 44-byte 0-frame osu! silent WAVs that Symphonia rejects. Returns `Ok(None)` for
/// non-PCM WAVs (e.g. ADPCM) so the caller falls back to Symphonia.
fn probe_riff_wav_header(path: &Path) -> Result<Option<AudioFileMetadata>, String> {
    let mut file = File::open(path).map_err(|e| format!("Opening {}: {e}", path.display()))?;
    let mut riff = [0u8; 12];
    if file.read_exact(&mut riff).is_err() {
        return Ok(None);
    }
    if &riff[0..4] != b"RIFF" || &riff[8..12] != b"WAVE" {
        return Ok(None);
    }

    let mut fmt_info: Option<(u16, u32, u16, u16)> = None; // (channels, rate, block_align, bits)
    let mut data_bytes: Option<u32> = None;

    for _ in 0..64 {
        let mut header = [0u8; 8];
        if file.read_exact(&mut header).is_err() {
            break;
        }
        let chunk_id = &header[0..4];
        let chunk_size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
        let padded = u64::from(chunk_size) + u64::from(chunk_size & 1);

        if chunk_id == b"fmt " && chunk_size >= 16 {
            let read_len = (chunk_size as usize).min(64);
            let mut buf = [0u8; 64];
            if file.read_exact(&mut buf[..read_len]).is_err() {
                return Ok(None);
            }
            let remaining = padded.saturating_sub(read_len as u64);
            if remaining > 0 && file.seek(SeekFrom::Current(remaining as i64)).is_err() {
                return Ok(None);
            }
            let audio_format = u16::from_le_bytes([buf[0], buf[1]]);
            let channels = u16::from_le_bytes([buf[2], buf[3]]);
            let sample_rate = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]);
            let block_align = u16::from_le_bytes([buf[12], buf[13]]);
            let bits = u16::from_le_bytes([buf[14], buf[15]]);

            let is_pcm_or_float = match audio_format {
                1 | 3 => true,
                0xFFFE if read_len >= 40 => {
                    let sub_format = u16::from_le_bytes([buf[24], buf[25]]);
                    sub_format == 1 || sub_format == 3
                }
                _ => false,
            };
            if !is_pcm_or_float {
                return Ok(None);
            }
            fmt_info = Some((channels, sample_rate, block_align, bits));
        } else if chunk_id == b"data" {
            data_bytes = Some(chunk_size);
            if fmt_info.is_some() {
                break;
            }
            if file.seek(SeekFrom::Current(padded as i64)).is_err() {
                break;
            }
        } else if file.seek(SeekFrom::Current(padded as i64)).is_err() {
            break;
        }
    }

    let (Some((channels, sample_rate, block_align, bits)), Some(data_bytes)) = (fmt_info, data_bytes)
    else {
        return Ok(None);
    };
    if channels == 0 || sample_rate == 0 || block_align == 0 || data_bytes == u32::MAX {
        return Ok(None);
    }
    let frames = u64::from(data_bytes) / u64::from(block_align);
    let duration_ms = sanitize_duration_ms(frames as f64 * 1000.0 / f64::from(sample_rate));
    Ok(Some(AudioFileMetadata {
        duration_ms,
        sample_rate,
        channels,
        bit_depth: (bits > 0).then_some(bits),
        codec: AudioCodec::Wav,
    }))
}

fn probe_symphonia_header(
    path: &Path,
    codec: AudioCodec,
    file_size: u64,
) -> Result<AudioFileMetadata, String> {
    let file = File::open(path).map_err(|e| format!("Opening {}: {e}", path.display()))?;
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
        hint.with_extension(ext);
    }
    let mut reader = symphonia::default::get_probe()
        .probe(
            &hint,
            MediaSourceStream::new(Box::new(file), Default::default()),
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| e.to_string())?;
    let track = reader
        .default_track(TrackType::Audio)
        .ok_or("No audio track")?
        .clone();
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or("Missing audio format")?
        .clone();
    let sample_rate = params.sample_rate.ok_or("Missing sample rate")?;
    let channels_usize = params
        .channels
        .as_ref()
        .map(|c| c.count())
        .ok_or("Missing channels")?;
    if channels_usize == 0 || sample_rate == 0 {
        return Err("Invalid audio format".into());
    }
    let channels = u16::try_from(channels_usize).unwrap_or(u16::MAX);
    let bit_depth = if codec.is_lossy() {
        None
    } else {
        params
            .bits_per_sample
            .or(params.bits_per_coded_sample)
            .and_then(|b| u16::try_from(b).ok())
            .filter(|&b| b > 0)
    };

    let duration_ms = if let Some(frames) = track.num_frames {
        frames as f64 * 1000.0 / f64::from(sample_rate)
    } else if let (Some(dur), Some(tb)) = (track.duration, track.time_base) {
        ticks_to_ms(dur.get(), Some(tb), sample_rate)
    } else {
        probe_duration_from_packets(reader.as_mut(), track.id, track.time_base, sample_rate, file_size)
    };

    Ok(AudioFileMetadata {
        duration_ms: sanitize_duration_ms(duration_ms),
        sample_rate,
        channels,
        bit_depth,
        codec,
    })
}

fn ticks_to_ms(ticks: u64, time_base: Option<TimeBase>, sample_rate: u32) -> f64 {
    if let Some(tb) = time_base {
        ticks as f64 * f64::from(tb) * 1000.0
    } else {
        ticks as f64 * 1000.0 / f64::from(sample_rate.max(1))
    }
}

fn probe_duration_from_packets(
    reader: &mut dyn symphonia::core::formats::FormatReader,
    track_id: u32,
    time_base: Option<TimeBase>,
    sample_rate: u32,
    file_size: u64,
) -> f64 {
    let estimate_mode = file_size > EXACT_PACKET_COUNT_MAX_BYTES;
    let limit = if estimate_mode {
        HEADERLESS_SAMPLE_PACKETS
    } else {
        MAX_SMALL_FILE_PACKETS
    };
    let mut packets = 0usize;
    let mut total_ticks = 0u64;
    let mut sampled_bytes = 0u64;
    let mut reached_eof = false;

    while packets < limit {
        match reader.next_packet() {
            Ok(Some(packet)) => {
                if packet.track_id != track_id {
                    continue;
                }
                packets += 1;
                total_ticks = total_ticks.saturating_add(packet.dur.get());
                sampled_bytes = sampled_bytes.saturating_add(packet.data.len() as u64);
            }
            Ok(None) | Err(_) => {
                reached_eof = true;
                break;
            }
        }
    }

    let sampled_ms = ticks_to_ms(total_ticks, time_base, sample_rate);
    if !reached_eof && estimate_mode && sampled_bytes > 0 && file_size > sampled_bytes {
        sampled_ms * (file_size as f64 / sampled_bytes as f64)
    } else {
        sampled_ms
    }
}

fn sanitize_duration_ms(ms: f64) -> f64 {
    if ms.is_finite() && ms > 0.0 { ms } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch_file(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dawsu_probe_{nanos}_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    fn write_wav(path: &Path, sample_rate: u32, channels: u16, bits: u16, audio_format: u16, frames: u32) {
        let block_align = channels * (bits / 8);
        let byte_rate = sample_rate * u32::from(block_align);
        let data_size = frames * u32::from(block_align);
        let riff_size = 36 + data_size;
        let mut bytes = Vec::with_capacity(44 + data_size as usize);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&riff_size.to_le_bytes());
        bytes.extend_from_slice(b"WAVE");
        bytes.extend_from_slice(b"fmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&audio_format.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&byte_rate.to_le_bytes());
        bytes.extend_from_slice(&block_align.to_le_bytes());
        bytes.extend_from_slice(&bits.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_size.to_le_bytes());
        bytes.resize(44 + data_size as usize, 0);
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn probes_pcm16_pcm24_float32_and_44_byte_silent_wav_headers() {
        let p16 = scratch_file("kick_16.wav");
        write_wav(&p16, 44_100, 1, 16, 1, 4_410);
        let m16 = probe_metadata(&p16).unwrap();
        assert_eq!(m16.sample_rate, 44_100);
        assert_eq!(m16.channels, 1);
        assert_eq!(m16.bit_depth, Some(16));
        assert_eq!(m16.codec, AudioCodec::Wav);
        assert!((m16.duration_ms - 100.0).abs() < 0.01);

        let p24 = scratch_file("snare_24.wav");
        write_wav(&p24, 48_000, 2, 24, 1, 24_000);
        let m24 = probe_metadata(&p24).unwrap();
        assert_eq!(m24.sample_rate, 48_000);
        assert_eq!(m24.channels, 2);
        assert_eq!(m24.bit_depth, Some(24));
        assert!((m24.duration_ms - 500.0).abs() < 0.01);

        let p32 = scratch_file("float_32.wav");
        write_wav(&p32, 96_000, 2, 32, 3, 9_600);
        let m32 = probe_metadata(&p32).unwrap();
        assert_eq!(m32.sample_rate, 96_000);
        assert_eq!(m32.bit_depth, Some(32));
        assert!((m32.duration_ms - 100.0).abs() < 0.01);

        let silent = scratch_file("silent_44.wav");
        write_wav(&silent, 44_100, 1, 16, 1, 0);
        assert_eq!(std::fs::metadata(&silent).unwrap().len(), 44);
        let ms = probe_metadata(&silent).unwrap();
        assert_eq!(ms.duration_ms, 0.0);
        assert_eq!(ms.sample_rate, 44_100);
        assert_eq!(ms.bit_depth, Some(16));

        for p in [&p16, &p24, &p32, &silent] {
            let _ = std::fs::remove_dir_all(p.parent().unwrap());
        }
    }

    #[test]
    fn probes_minimal_flac_and_rejects_unsupported_extension() {
        // Minimal valid 48 kHz stereo 24-bit FLAC stream with STREAMINFO (total_samples = 48_000 = 1.0 s).
        let mut flac = Vec::new();
        flac.extend_from_slice(b"fLaC");
        // Last metadata block (0x80) | STREAMINFO (0x00), length = 34 bytes
        flac.push(0x80);
        flac.extend_from_slice(&[0x00, 0x00, 34]);
        // min_block_size = 4096, max_block_size = 4096
        flac.extend_from_slice(&4096u16.to_be_bytes());
        flac.extend_from_slice(&4096u16.to_be_bytes());
        // min_frame_size = 0 (3B), max_frame_size = 0 (3B)
        flac.extend_from_slice(&[0; 6]);
        // Packed 64 bits: sample_rate (20 bits) | (channels-1) (3 bits) | (bps-1) (5 bits) | total_samples (36 bits)
        let sr: u64 = 48_000;
        let ch: u64 = 2 - 1;
        let bps: u64 = 24 - 1;
        let total: u64 = 48_000;
        let packed: u64 = (sr << 44) | (ch << 41) | (bps << 36) | total;
        flac.extend_from_slice(&packed.to_be_bytes());
        // MD5 signature (16 zero bytes)
        flac.extend_from_slice(&[0; 16]);

        let flac_path = scratch_file("clap_24.flac");
        std::fs::write(&flac_path, flac).unwrap();
        let meta = probe_metadata(&flac_path).unwrap();
        assert_eq!(meta.codec, AudioCodec::Flac);
        assert_eq!(meta.sample_rate, 48_000);
        assert_eq!(meta.channels, 2);
        assert_eq!(meta.bit_depth, Some(24));
        assert!((meta.duration_ms - 1000.0).abs() < 0.01);

        let txt = flac_path.parent().unwrap().join("notes.txt");
        std::fs::write(&txt, b"hello").unwrap();
        assert!(probe_metadata(&txt).is_err());

        let _ = std::fs::remove_dir_all(flac_path.parent().unwrap());
    }

    #[test]
    fn probes_headerless_cbr_mp3_frames_with_lossy_none_bit_depth() {
        // Minimal valid MPEG-1 Layer III 128 kbps 44.1 kHz stereo frame (417 bytes, 1152 samples).
        let frame_len = 417usize;
        let mut frame = vec![0u8; frame_len];
        frame[0] = 0xFF;
        frame[1] = 0xFB; // MPEG1, Layer III, no CRC
        frame[2] = 0x90; // 128 kbps, 44.1 kHz, no padding
        frame[3] = 0x00; // Stereo

        let mut mp3 = Vec::with_capacity(frame_len * 10);
        for _ in 0..10 {
            mp3.extend_from_slice(&frame);
        }
        let mp3_path = scratch_file("snare.mp3");
        std::fs::write(&mp3_path, &mp3).unwrap();
        let meta = probe_metadata(&mp3_path).unwrap();
        assert_eq!(meta.codec, AudioCodec::Mp3);
        assert_eq!(meta.sample_rate, 44_100);
        assert_eq!(meta.channels, 2);
        assert_eq!(meta.bit_depth, None);
        // 10 frames * 1152 / 44100 * 1000 ~= 261.22 ms
        assert!((meta.duration_ms - 261.22).abs() < 5.0, "got {}", meta.duration_ms);

        let _ = std::fs::remove_dir_all(mp3_path.parent().unwrap());
    }
}
