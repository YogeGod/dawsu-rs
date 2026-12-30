//! Worker-side checks for the original and the new mapset slot.
use crate::{
    layers,
    pending::{self, Pending},
};
use dawsu_audio::{AudioClip, decode_bytes_bounded};
use dawsu_foundation::{CustomIndex, SampleIdentity, digest::sha256_hex};
use dawsu_hitsounding::rules::{read_sample_file_name, standard_plays};
use std::{collections::BTreeSet, path::Path};

pub(super) fn source(root: &Path, pending: &Pending, name: &str, clip: &AudioClip, lane: &SampleIdentity) -> Result<String, String> {
    pending::bare_name(name)?;
    if let SampleIdentity::Standard { set, sound: dawsu_foundation::Sound::Hit(role), index } = lane {
        let listing = pending::listing(root, pending)?;
        let folder = dawsu_osu_format::FolderIndex::new(&listing);
        if standard_plays(&folder, *set, *role, index.get() as i32).as_deref() != Some(name) {
            return Err("The original lane now plays a different file.".into());
        }
    }
    let bytes = if let Some(file) = pending.get(name) {
        file.kept_bytes()?
    } else {
        let path = crate::safe_child(root, name)?;
        if path.metadata().map_err(|e| e.to_string())?.len() > 32 * 1024 * 1024 {
            return Err("Choose a smaller one-shot.".into());
        }
        std::fs::read(path).map_err(|e| e.to_string())?
    };
    let digest = sha256_hex(&bytes);
    let decoded = decode_bytes_bounded(bytes, Path::new(name).extension().and_then(|e| e.to_str()), 48_000 * 30 * 2)?;
    if decoded.channels != clip.channels || decoded.sample_rate != clip.sample_rate || decoded.samples != clip.samples {
        return Err("The original changed. Reload the map before shortening this hit.".into());
    }
    Ok(digest)
}

struct Taken {
    indexes: BTreeSet<u32>,
    names: BTreeSet<String>,
}
impl Taken {
    fn read(root: &Path, pending: &Pending, own_claim: Option<&str>) -> Result<Self, String> {
        let files = pending::listing(root, pending)?;
        let (indexes, names) = layers::reservations(root, &files)?;
        let mut taken = Self { indexes, names };
        let claims = pending.checked_claimed_names()?;
        for name in files.into_iter().chain(claims.into_iter().filter(|name| Some(name.as_str()) != own_claim)) {
            taken.reserve(&name);
        }
        Ok(taken)
    }
    fn reserve(&mut self, name: &str) {
        self.names.insert(name.to_ascii_lowercase());
        if let Some(SampleIdentity::Standard { index, .. }) = read_sample_file_name(name) {
            self.indexes.insert(index.get());
        }
    }
    fn free(&self, name: &str) -> bool {
        !self.names.contains(&name.to_ascii_lowercase())
            && !matches!(read_sample_file_name(name),Some(SampleIdentity::Standard{index,..}) if self.indexes.contains(&index.get()))
    }
}

pub(super) fn allocate(root: &Path, pending: &Pending, lanes: &[SampleIdentity], lane: &SampleIdentity) -> Result<String, String> {
    let mut taken = Taken::read(root, pending, None)?;
    for item in lanes {
        match item {
            SampleIdentity::File(name) => taken.reserve(name),
            SampleIdentity::Standard { index, .. } => {
                taken.indexes.insert(index.get());
            }
        }
    }
    let stem = match lane {
        SampleIdentity::Standard { set, sound, .. } => crate::lane_name(&SampleIdentity::Standard { set: *set, sound: *sound, index: CustomIndex::new(0) }),
        SampleIdentity::File(_) => "dawsu-cut-".into(),
    };
    (2..=i32::MAX).map(|i| format!("{stem}{i}.wav")).find(|name| taken.free(name)).ok_or_else(|| "No free sample name.".into())
}

pub(crate) fn check_slot(root: &Path, pending: &Pending, name: &str, saved: Option<&str>) -> Result<(), String> {
    // Apply has just acquired this exact claim. Redo has not.
    let taken = Taken::read(root, pending, saved.is_none().then_some(name))?;
    if let Some(hash) = saved {
        // A saved output may now be named by the saved difficulty. Never replace it.
        if pending.get(name).is_some_and(|p| p.sha256 == hash) || pending::slot_digest(root, name)?.as_deref() == Some(hash) {
            return Ok(());
        }
    }
    if !taken.free(name) {
        return Err(format!("{name} is now reserved. No hits changed."));
    }
    Ok(())
}
