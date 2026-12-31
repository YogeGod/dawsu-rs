//! Mania (Mode 3) hitsound difficulty parser and importer.
//!
//! Many osu! mappers author hitsounds in an osu!mania difficulty where each column or hit
//! object carries a custom sample filename or a standard hitsound + volume. This module
//! parses a Mode 3 `.osu` file using osu!lazer's control-point and sample-bank rules and
//! emits a sorted, deduplicated list of [`ImportedManiaHit`] values ready to apply onto an
//! open difficulty's timeline.

use crate::lazer::control_points::{CONTROL_POINT_LENIENCY, ControlPoints, offset_for};
use crate::lazer::samples::{LegacySample, SampleBankInfo, convert_sound_type};
use crate::rules::played_volume;
use dawsu_foundation::{CustomIndex, Hitsound, SampleIdentity, SampleSet, SliderSound, Sound};
use dawsu_osu_format::OsuFile;
use dawsu_osu_format::number::parse_int;

/// One resolved hitsound hit imported from an osu!mania (Mode 3) difficulty.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedManiaHit {
    pub time_ms: f64,
    pub lane: SampleIdentity,
    pub volume: i32,
}

/// Parses raw `.osu` bytes as a Mode 3 (osu!mania) hitsound difficulty.
pub fn parse_mania_hitsounds_bytes(bytes: &[u8]) -> Result<Vec<ImportedManiaHit>, String> {
    let read = OsuFile::read(bytes.to_vec());
    parse_mania_hitsounds(&read.file)
}

/// Parses an [`OsuFile`] as a Mode 3 (osu!mania) hitsound difficulty and returns
/// deduplicated hits sorted by time.
///
/// Refuses non-mania difficulties with a clear plain-English error.
pub fn parse_mania_hitsounds(file: &OsuFile) -> Result<Vec<ImportedManiaHit>, String> {
    let mode = file.general("Mode").and_then(|m| parse_int(&m).ok()).unwrap_or(0);
    if mode != 3 {
        let mode_name = match mode {
            0 => "osu!standard",
            1 => "osu!taiko",
            2 => "osu!catch",
            _ => "another game mode",
        };
        return Err(format!("That file is an {mode_name} difficulty (Mode: {mode}), not an osu!mania (Mode: 3) hitsound difficulty."));
    }

    let offset = offset_for(file.format_version());
    let cp = ControlPoints::from_file(file);

    let mut raw: Vec<ImportedManiaHit> = Vec::new();
    for obj in file.hit_objects() {
        let time_ms = obj.time() + offset;
        if !time_ms.is_finite() {
            continue;
        }
        let bank = SampleBankInfo::default().read(obj.hit_sample(), false);
        let lookup_time = time_ms + CONTROL_POINT_LENIENCY;
        let point = cp.sample_point_at(lookup_time);
        for sample in convert_sound_type(obj.hitsound(), &bank) {
            let applied = sample.apply(point);
            let lane = legacy_to_identity(&applied);
            let volume = played_volume(applied.volume);
            raw.push(ImportedManiaHit { time_ms, lane, volume });
        }
    }

    // Sort by time, then lane identity for deterministic deduplication.
    raw.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms).then_with(|| a.lane.cmp(&b.lane)));

    // Deduplicate hits on the same lane at effectively the same timestamp (< 0.5 ms),
    // keeping the louder volume when multiple mania columns trigger the same sample.
    let mut deduped: Vec<ImportedManiaHit> = Vec::with_capacity(raw.len());
    for hit in raw {
        if let Some(prev) = deduped.iter_mut().rev().take_while(|p| (hit.time_ms - p.time_ms).abs() < 0.5).find(|p| p.lane == hit.lane) {
            if hit.volume > prev.volume {
                prev.volume = hit.volume;
            }
        } else {
            deduped.push(hit);
        }
    }

    Ok(deduped)
}

fn legacy_to_identity(sample: &LegacySample) -> SampleIdentity {
    if let Some(filename) = &sample.filename {
        // A named sample selects an exact file, even when its stem is a standard slot.
        return SampleIdentity::File(filename.clone());
    }
    let sound = match sample.name.as_str() {
        "hitwhistle" => Sound::Hit(Hitsound::Whistle),
        "hitfinish" => Sound::Hit(Hitsound::Finish),
        "hitclap" => Sound::Hit(Hitsound::Clap),
        "sliderslide" => Sound::Slider(SliderSound::Slide),
        "sliderwhistle" => Sound::Slider(SliderSound::Whistle),
        "slidertick" => Sound::Slider(SliderSound::Tick),
        _ => Sound::Hit(Hitsound::Normal),
    };
    let set = match sample.bank.as_str() {
        "soft" => SampleSet::Soft,
        "drum" => SampleSet::Drum,
        _ => SampleSet::Normal,
    };
    SampleIdentity::Standard { set, sound, index: CustomIndex::new(sample.custom_sample_bank().max(0) as u32) }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-hitsounding/unit/mania_import.rs"]
mod tests;
