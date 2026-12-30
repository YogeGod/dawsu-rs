//! Recovery records are versioned independently from saved editing sessions.
use super::*;
use std::io::BufReader;

pub(super) fn version<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let version = u64::deserialize(deserializer)?;
    if !(u64::from(VERSION)..=u64::from(CHOKE_VERSION)).contains(&version) {
        return Err(serde::de::Error::custom(format!("Unsupported recovery copy version {version}.")));
    }
    Ok(version as u32)
}

pub(super) fn read_record<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Record<T>, String> {
    let file = fs::File::open(path).map_err(|error| format!("Opening the recovery copy: {error}"))?;
    let record: Record<T> = serde_json::from_reader(BufReader::new(file)).map_err(|error| format!("Reading the recovery copy: {error}"))?;
    if path.file_name().and_then(|name| name.to_str()) != Some(record.offer.id.as_str()) {
        return Err("The recovery copy has the wrong identifier.".into());
    }
    Ok(record)
}

pub(super) fn needs_v3(working: &Working, last_save: Option<&LastSave>) -> bool {
    let extended = |h: &WorkingHits| h.choke_rules.is_some() || h.samples_match_playback_rate.is_some();
    extended(&working.hits) || last_save.is_some_and(|s| s.projected.is_some() || extended(&s.hits) || s.drawn.as_ref().is_some_and(extended))
}

pub(crate) fn read_copy(path: &Path) -> Result<RecoveryCopy, String> {
    let metadata = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !metadata.is_file() {
        return Err("The recovery copy is not a regular file.".into());
    }
    let copy: RecoveryCopy = read_record(path)?;
    if (copy.version == CHOKE_VERSION) != needs_v3(&copy.checkpoint.working, copy.checkpoint.last_save.as_ref()) {
        return Err("The recovery version does not match its sample stop rules or playback rate.".into());
    }
    let source = copy.source();
    if !source.is_absolute() || !source.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("osu")) {
        return Err("Invalid source path in the recovery copy.".into());
    }
    Ok(copy)
}
