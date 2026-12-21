//! Immutable, paired recovery copies for projects older builds cannot read.
use super::*;

fn keep(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if path.try_exists().map_err(|e| e.to_string())? {
        if fs::read(path).map_err(|e| e.to_string())? != bytes {
            return Err("The existing source-moment backup changed. Save paused.".into());
        }
        return Ok(());
    }
    safe_write::create(path, bytes).map_err(|e| e.to_string())
}

impl Project {
    pub(crate) fn keep_source_pair(&self, map: &[u8], audio: &BTreeMap<PathBuf, String>, settings: Option<&SessionSettings>) -> Result<(), String> {
        let bytes = match settings {
            Some(next) => serde_json::to_vec_pretty(&FileData { version: file_version(next), settings: next.clone() }).map_err(|e| e.to_string())?,
            None => match &self.expected {
                Some(previous) => previous.clone(),
                None => return Ok(()),
            },
        };
        let root = self.path.parent().unwrap().join("source-moments");
        let pair = root.join(sha256_hex(format!("{}{}", sha256_hex(map), sha256_hex(&bytes)).as_bytes()));
        fs::create_dir_all(&pair).map_err(|e| e.to_string())?;
        for (path, digest) in audio {
            let sound = fs::read(path).map_err(|e| format!("Backing up {} failed. {e}", path.display()))?;
            if sha256_hex(&sound) != *digest {
                return Err(format!("{} changed before the backup finished. Save paused.", path.display()));
            }
            keep(&root.join(digest), &sound)?;
        }
        keep(&pair.join("map.osu"), map)?;
        keep(&pair.join("project.json"), &bytes)
    }
}
