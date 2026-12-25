//! The recovery copies the start screen offers. It asks every 2 seconds, so a copy is read again only
//! when its file changed.

use super::*;
use std::{collections::HashMap, time::SystemTime};

/// The offers read so far, by file, with the size and time the file had.
#[derive(Default)]
pub(crate) struct KnownOffers(HashMap<PathBuf, ((u64, SystemTime), RecoveryOffer)>);

pub(crate) fn offers(root: &Path, known: &mut KnownOffers) -> Result<Vec<RecoveryOffer>, String> {
    let entries = match fs::read_dir(root.join("recovery")) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let mut now = HashMap::new();
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        if !entry.file_name().to_str().is_some_and(valid_id) || !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        let path = entry.path();
        // Asked before the copy is read: one that is written meanwhile is read again next time.
        let Ok(stamp) = fs::metadata(&path).and_then(|meta| Ok((meta.len(), meta.modified()?))) else { continue };
        let offer = match known.0.remove(&path) {
            Some((read_at, offer)) if read_at == stamp => offer,
            _ => match read_record::<SourceOnly>(&path) {
                Ok(record) => RecoveryOffer { source: record.checkpoint.source, ..record.offer },
                Err(_) => continue,
            },
        };
        now.insert(path, (stamp, offer));
    }
    known.0 = now;
    let mut offers: Vec<RecoveryOffer> = known.0.values().map(|(_, offer)| offer.clone()).collect();
    offers.sort_by(|left, right| right.created_ms.cmp(&left.created_ms).then_with(|| left.id.cmp(&right.id)));
    Ok(offers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawsu_test_support::Scratch;

    fn write(path: &Path, difficulty: &str) {
        let id = path.file_name().unwrap().to_str().unwrap();
        let copy = serde_json::json!({
            "version": VERSION,
            "offer": { "id": id, "mapset": "Set", "difficulty": difficulty, "created_ms": 1 },
            "checkpoint": { "source": "C:/Songs/Set/a.osu" },
        });
        fs::write(path, copy.to_string()).unwrap();
    }

    #[test]
    fn a_copy_is_read_again_only_when_its_file_changed() {
        let scratch = Scratch::new("recovery-offers-known");
        let folder = scratch.path("recovery");
        fs::create_dir_all(&folder).unwrap();
        let (a, b) = (folder.join("a.json"), folder.join("b.json"));
        write(&a, "Hard");
        write(&b, "Easy");
        let mut known = KnownOffers::default();
        let mut names = || -> Vec<String> { offers(scratch.dir(), &mut known).unwrap().into_iter().map(|offer| offer.difficulty).collect() };
        assert_eq!(names(), ["Hard", "Easy"]);

        // Same size and time: the copy is known, so its new text is not read.
        let time = fs::metadata(&a).unwrap().modified().unwrap();
        write(&a, "Soft");
        fs::File::options().write(true).open(&a).unwrap().set_modified(time).unwrap();
        assert_eq!(names(), ["Hard", "Easy"]);

        // A later time: it is read again.
        fs::File::options().write(true).open(&a).unwrap().set_modified(time + std::time::Duration::from_secs(2)).unwrap();
        assert_eq!(names(), ["Soft", "Easy"]);

        fs::remove_file(&b).unwrap();
        assert_eq!(names(), ["Soft"]);
        write(&b, "Insane");
        assert_eq!(names(), ["Soft", "Insane"]);
    }
}
