//! Edit > Save selection as sound set: the library write, after the application has checked the
//! selection and found each hit's sample file.

use crate::library::{LIBRARY_FOLDER, index_written, library_sets, new_id, set_file_name};
use dawsu_foundation::{SampleIdentity, safe_write};
use dawsu_hitsounding::rules::lane_name;
use dawsu_hitsounding::sound_sets::{SetLane, SetSource};
use dawsu_hitsounding::{Hitsounds, Lane, LaneSource, MomentId};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// Why saving a set was refused. `NameTaken` asks for another name.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveSetError {
    NameTaken(String),
    Refused(String),
}

pub struct PreparedSaveSoundSetItem {
    pub original_key: String,
    pub lane: dawsu_hitsounding::sound_sets::SetLane,
    pub volume: i32,
    pub path: PathBuf,
    pub lane_name: String,
}

pub struct PreparedSaveSoundSet {
    pub library: PathBuf,
    pub name: String,
    pub silent: usize,
    pub items: Vec<PreparedSaveSoundSetItem>,
}

/// Validated selection ready for sample-path resolution and disk-size checks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionValidation {
    pub name: String,
    pub silent: usize,
    pub lanes: Vec<(SampleIdentity, i32)>,
}

/// Validates a sound-set name and selected `(moment, lane)` hits according to capture rules:
/// non-empty name <= 128 UTF-16 units, all hits at one timestamp, silent (volume 0) hits omitted,
/// duplicate lanes at different volumes refused, 1..=128 sounding lanes.
pub fn validate_save_selection(hits: &Hitsounds, selected: &[(MomentId, SampleIdentity)], name: &str) -> Result<SelectionValidation, SaveSetError> {
    let refused = |why: String| SaveSetError::Refused(why);
    let name = name.trim();
    if name.is_empty() {
        return Err(refused("Name the saved hit.".into()));
    }
    if name.encode_utf16().count() > 128 {
        return Err(refused("A saved hit name can have at most 128 characters.".into()));
    }
    if selected.is_empty() {
        return Err(refused("Select the sounds to save.".into()));
    }
    let mut keys: Vec<(usize, &SampleIdentity)> = selected.iter().map(|(m, lane)| (m.0, lane)).collect();
    keys.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    let mut times: BTreeSet<u64> = BTreeSet::new();
    for &(moment_idx, _) in &keys {
        let moment = hits.moments().get(moment_idx).ok_or_else(|| refused("Select the sounds to save.".into()))?;
        times.insert(moment.time().ms().to_bits());
    }
    if times.len() != 1 {
        return Err(refused("Select sounds at one time to save them as one hit.".into()));
    }
    let mut lanes: Vec<(SampleIdentity, i32)> = Vec::new();
    let mut silent = 0;
    for (moment_idx, lane) in keys {
        let volume = hits.moment(MomentId(moment_idx)).hit_volume(lane);
        if volume == 0 {
            silent += 1;
            continue;
        }
        match lanes.iter().find(|(existing, _)| existing == lane) {
            Some((_, v)) if *v == volume => {}
            Some(_) => return Err(refused(format!("{} is selected twice at this time.", lane_name(lane)))),
            None => lanes.push((lane.clone(), volume)),
        }
    }
    if lanes.is_empty() {
        return Err(refused("Every selected sound is silent. Select sounds you can hear.".into()));
    }
    if lanes.len() > 128 {
        return Err(refused("A saved hit holds at most 128 sounds.".into()));
    }
    Ok(SelectionValidation { name: name.to_string(), silent, lanes })
}

/// Resolves each validated lane to its sample file, checks `.wav` requirement for skin sounds and
/// enforces the 32 MB per-file and 64 MB total audio limits.
pub fn prepare_save_sound_set_items(
    library: PathBuf,
    validation: SelectionValidation,
    hits: &Hitsounds,
    resolve_sample: impl Fn(&Lane) -> Result<PathBuf, String>,
) -> Result<PreparedSaveSoundSet, SaveSetError> {
    let refused = |why: String| SaveSetError::Refused(why);
    let mut items = Vec::with_capacity(validation.lanes.len());
    let mut total = 0u64;
    for (identity, volume) in validation.lanes {
        let name = lane_name(&identity);
        let unusable = |why: &str| refused(format!("{name} {why}, so it can't go in a saved hit."));
        let unreadable = || refused(format!("Could not read {name}. Check that another program is not using it."));
        let model = hits.lane(&identity).ok_or_else(|| unusable("has no lane"))?;
        let path = resolve_sample(model).map_err(|_| unusable("wasn't found"))?;
        let (source, file) = match &model.source {
            LaneSource::File(file) => (SetSource::File, file.clone()),
            LaneSource::Skin => (SetSource::Skin, lane_name(&model.plays_as())),
        };
        if source == SetSource::Skin && !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")) {
            return Err(unusable("is not a .wav file in the default samples"));
        }
        let size = std::fs::metadata(&path).map_err(|_| unreadable())?.len();
        if size > 32 * 1024 * 1024 {
            return Err(unusable("is over 32 MB"));
        }
        total += size;
        if total > 64 * 1024 * 1024 {
            return Err(refused("The selected sounds are over 64 MB together, so they can't be one saved hit.".into()));
        }
        let lane = SetLane { source, name: file, missing: false, kept: Default::default() };
        items.push(PreparedSaveSoundSetItem { original_key: lane.key(), lane, volume, path, lane_name: name });
    }
    Ok(PreparedSaveSoundSet { library, name: validation.name, silent: validation.silent, items })
}

pub fn execute_save_sound_set(prepared: PreparedSaveSoundSet) -> Result<(String, usize), SaveSetError> {
    let refused = |why: String| SaveSetError::Refused(why);
    let PreparedSaveSoundSet { library, name, silent, items } = prepared;
    let lower = name.to_lowercase();
    if library_sets(&library).0.iter().any(|(_, s)| s.name.trim().to_lowercase() == lower) {
        return Err(SaveSetError::NameTaken(format!("The library already has a saved hit named \"{name}\". Choose another name.")));
    }
    let mut captured = Vec::with_capacity(items.len());
    for item in items {
        let unreadable = || refused(format!("Could not read {}. Check that another program is not using it.", item.lane_name));
        let audio = std::fs::read(&item.path).map_err(|_| unreadable())?;
        captured.push(dawsu_hitsounding::sound_sets::CapturedHit { original_key: item.original_key, lane: item.lane, volume: item.volume, audio });
    }
    let set = dawsu_hitsounding::sound_sets::capture(&mut || new_id(&name), &name, captured).map_err(|e| refused(format!("{name}: {e}")))?;
    let text = dawsu_hitsounding::sound_sets::write_dawsuset(&set).map_err(|e| refused(format!("{name}: {e}")))?;
    let folder = library.join(LIBRARY_FOLDER);
    let file_name = set_file_name(&name, &set.id);
    std::fs::create_dir_all(&folder)
        .map_err(|_| refused(format!("Could not create the library's {LIBRARY_FOLDER} folder. Check that the library folder can be written to.")))?;
    if let Err(error) = safe_write::create(&folder.join(&file_name), text.as_bytes()) {
        return Err(refused(save_failure(&name, &error)));
    }
    index_written(&folder.join(&file_name), text.as_bytes());
    Ok((name, silent))
}

/// The message for a failed library write. Only a hard link the drive can't make (FAT and exFAT:
/// Windows' ERROR_INVALID_FUNCTION, raw OS error 1, or `Unsupported`) asks for another drive;
/// any other failure names the set.
pub fn save_failure(name: &str, error: &dawsu_foundation::Error) -> String {
    let dawsu_foundation::Error::Io { step, source, .. } = error;
    let unsupported = source.kind() == std::io::ErrorKind::Unsupported || (cfg!(windows) && source.raw_os_error() == Some(1));
    if *step == "creating the file" && unsupported {
        "This drive can't hold the library. Choose a library on an NTFS drive.".into()
    } else {
        format!("Could not save {name} to the library. Check that another program is not using it.")
    }
}

#[cfg(test)]
#[path = "../../../tests/crates/dawsu-sound-sets/unit/save.rs"]
mod tests;
