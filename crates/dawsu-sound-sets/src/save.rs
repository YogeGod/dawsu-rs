//! Edit > Save selection as sound set: the library write, after the application has checked the
//! selection and found each hit's sample file.

use crate::library::{LIBRARY_FOLDER, index_written, library_sets, new_id, set_file_name};
use dawsu_foundation::safe_write;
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

pub fn execute_save_sound_set(prepared: PreparedSaveSoundSet) -> Result<(String, usize), SaveSetError> {
    let refused = |why: String| SaveSetError::Refused(why);
    let PreparedSaveSoundSet { library, name, silent, items } = prepared;
    let lower = name.to_lowercase();
    if library_sets(&library).0.iter().any(|(_, s)| s.name.trim().to_lowercase() == lower) {
        return Err(SaveSetError::NameTaken(format!("The library already has a sound set named \"{name}\". Choose another name.")));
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
mod tests {
    use super::*;

    #[test]
    fn only_a_hard_link_the_drive_cant_make_asks_for_another_drive() {
        let io = |step: &'static str, source: std::io::Error| dawsu_foundation::Error::Io { step, path: PathBuf::from("Kick.dawsuset"), source };
        let drive = "This drive can't hold the library. Choose a library on an NTFS drive.";
        let plain = "Could not save Kick to the library. Check that another program is not using it.";
        assert_eq!(save_failure("Kick", &io("creating the file", std::io::Error::from(std::io::ErrorKind::Unsupported))), drive);
        let invalid_function = save_failure("Kick", &io("creating the file", std::io::Error::from_raw_os_error(1)));
        assert_eq!(invalid_function, if cfg!(windows) { drive } else { plain }, "ERROR_INVALID_FUNCTION is Windows' code");
        for source in [
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
            std::io::Error::from_raw_os_error(5),
            std::io::Error::from_raw_os_error(112),
            std::io::Error::from(std::io::ErrorKind::AlreadyExists),
        ] {
            assert_eq!(save_failure("Kick", &io("creating the file", source)), plain);
        }
        assert_eq!(save_failure("Kick", &io("writing the temporary file", std::io::Error::from(std::io::ErrorKind::Unsupported))), plain, "only the link step");
    }
}
